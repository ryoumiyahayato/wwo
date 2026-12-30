use super::{local_id, InitialWorld, OrganizationDirectory, WorldSources};
use crate::administrative::{AdminId, AdminStateRecord, AdminStateTable, BattleControlChange, Occupation};
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PoliticalOrganizationKind {
    Government,
    Warlord,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PoliticalOrganizationSeed {
    pub id: String,
    pub name: String,
    pub kind: PoliticalOrganizationKind,
}

#[derive(Clone, Debug)]
pub struct PoliticalOrganization {
    pub identity: PoliticalOrganizationSeed,
    pub opening_polity_id: Option<String>,
    pub predecessor: Option<String>,
    pub founded_minute: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum InitialController {
    Existing(String),
    Founded(PoliticalOrganizationSeed),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerritorialChange {
    Initialize { regions: BTreeSet<AdminId>, controller: InitialController },
    Transfer { regions: BTreeSet<AdminId>, from: String, to: String },
    Secede { regions: BTreeSet<AdminId>, from: String, founded: PoliticalOrganizationSeed },
    Merge { from: String, into: String },
}

/// The world receives an adjudicated outcome with the source's stable event ID.
/// Its occupation status is explicit and independent of legal title.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerritorialOrder {
    pub id: String,
    pub change: TerritorialChange,
    pub occupation: Occupation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerritorialDelta {
    pub admin_id: AdminId,
    pub previous_controller: Option<String>,
    pub previous_occupation: Occupation,
    pub controller: String,
    pub occupation: Occupation,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerritorialEvent {
    pub order: TerritorialOrder,
    pub minute: i64,
    /// Number of already committed battle control outcomes at this point.
    pub battle_controls_before: usize,
    pub rejected: bool,
    pub changes: Vec<TerritorialDelta>,
}

pub(in crate::formal_bootstrap) struct OpeningGovernments {
    pub(super) geography: super::government::GovernmentGeography,
    rows: BTreeMap<String, PoliticalOrganization>,
    by_polity: BTreeMap<String, String>,
}

impl OpeningGovernments {
    pub(super) fn load(world: &WorldSources) -> io::Result<Self> {
        let geography = super::government::GovernmentGeography::load(world)?;
        let mut rows = BTreeMap::new();
        let mut by_polity = BTreeMap::new();
        // The dated diplomatic roster is a subset of the geographical register.
        for office in geography.rows.values() {
            let Some(polity) = world.polities().get(&office.polity) else { continue };
            if !matches!(polity.relationship.as_str(), "independent_state" | "belligerent_state") {
                continue;
            }
            let id = office.organization.clone();
            let polity_id = polity.runtime_id();
            // Diplomatic recognition of belligerents does not establish territorial control.
            if polity.relationship == "independent_state" {
                by_polity.insert(polity_id.clone(), id.clone());
            }
            rows.insert(id.clone(), PoliticalOrganization {
                identity: PoliticalOrganizationSeed {
                    id,
                    name: polity.name_zh.clone(),
                    kind: PoliticalOrganizationKind::Government,
                },
                opening_polity_id: Some(polity_id),
                predecessor: None,
                founded_minute: 0,
            });
        }
        Ok(Self { geography, rows, by_polity })
    }

    pub(in crate::formal_bootstrap) fn for_polity(&self, polity: &str) -> Option<&str> {
        self.by_polity.get(polity).map(String::as_str)
    }

    pub(in crate::formal_bootstrap) fn contains(&self, id: &str) -> bool {
        self.rows.contains_key(id)
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(transparent)]
pub(super) struct TerritorialHistory {
    events: Vec<TerritorialEvent>,
    #[serde(skip)]
    by_id: BTreeMap<String, usize>,
    #[serde(skip)]
    founded: BTreeMap<String, PoliticalOrganization>,
    #[serde(skip)]
    successors: BTreeMap<String, String>,
}

impl TerritorialEvent {
    pub(in crate::formal_bootstrap) fn cedes(&self, district: AdminId, issuer: &str, parent: Option<&str>) -> bool {
        !self.rejected && self.order.peace_cession()
            && matches!(&self.order.change, TerritorialChange::Transfer { regions, from, to }
                if regions.contains(&district) && to != issuer && (from == issuer || Some(from.as_str()) == parent))
    }
}

impl TerritorialHistory {
    // Legal title follows ratified transfers, not the most recent battle. In
    // particular an earlier treaty can supersede the opening map's sovereign.
    fn civil_title<'a>(&'a self, initial: &'a AdminStateTable, district: AdminId) -> Option<&'a str> {
        let mut title = self.events.iter().rev().filter(|e| !e.rejected && e.order.occupation == Occupation::Unoccupied)
            .find_map(|e| e.changes.binary_search_by_key(&district, |c| c.admin_id).ok()
                .map(|i| e.changes[i].controller.as_str()))
            .or_else(|| initial.get(district)?.controlling_government_org_id.as_deref())?;
        while let Some(successor) = self.successors.get(title) { title = successor; }
        Some(title)
    }
    pub(super) fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    fn active(&self, opening: &OpeningGovernments, id: &str) -> bool {
        !self.successors.contains_key(id) && (opening.contains(id) || self.founded.contains_key(id))
    }

    fn validate_schedule(
        mut self, directory: &OrganizationDirectory, active: &AdminStateTable, mut state: Arc<AdminStateTable>,
        schedule: &BTreeMap<i64, Vec<TerritorialOrder>>, now: i64, admitted: Option<&str>,
    ) -> io::Result<()> {
        let mut scheduled = BTreeSet::new();
        for (&minute, orders) in schedule {
            if minute <= now || orders.is_empty() {
                return Err(invalid("scheduled territorial events must have a future minute"));
            }
            for order in orders {
                if !order.valid() || self.by_id.contains_key(&order.id) || !scheduled.insert(&order.id) {
                    return Err(invalid("invalid or repeated scheduled territorial event"));
                }
                let result = self.apply(directory, active, &mut state, order.clone(), minute);
                if admitted == Some(order.id.as_str()) { result?; }
            }
        }
        Ok(())
    }

    fn apply(
        &mut self,
        directory: &OrganizationDirectory,
        active: &AdminStateTable,
        state: &mut Arc<AdminStateTable>,
        order: TerritorialOrder,
        minute: i64,
    ) -> io::Result<usize> {
        if let Some(&index) = self.by_id.get(&order.id) {
            return if self.events[index].order == order {
                Ok(index)
            } else {
                Err(invalid("territorial event ID already has a different outcome"))
            };
        }
        if !order.valid() || minute < self.events.last().map_or(0, |event| event.minute)
        {
            return Err(invalid("invalid territorial event ID, occupation or time"));
        }

        let opening = &directory.governments;
        let merged_regions;
        let (regions, from, to, founded) = match &order.change {
            TerritorialChange::Initialize { regions, controller } => match controller {
                InitialController::Existing(to) => (regions, None, to, None),
                InitialController::Founded(seed) => (regions, None, &seed.id, Some(seed)),
            },
            TerritorialChange::Transfer { regions, from, to } => (regions, Some(from), to, None),
            TerritorialChange::Secede { regions, from, founded } => {
                if !state.controlled_by(from).any(|id| !regions.contains(&id)) {
                    return Err(invalid("secession requires remaining territory under its predecessor"));
                }
                (regions, Some(from), &founded.id, Some(founded))
            }
            TerritorialChange::Merge { from, into } => {
                merged_regions = state.controlled_by(from).collect();
                (&merged_regions, Some(from), into, None)
            }
        };
        let target_valid = match founded {
            Some(seed) => seed.id.strip_prefix("organization:gov_").is_some_and(local_id)
                && seed.id.len() <= 240 && !seed.name.trim().is_empty() && seed.name.len() <= 240
                && !directory.rows.contains_key(to) && !opening.contains(to) && !self.founded.contains_key(to),
            None => self.active(opening, to),
        };
        if regions.is_empty() || !target_valid
            || from.is_some_and(|from| from == to || !self.active(opening, from))
        {
            return Err(invalid("invalid territorial source, destination or region set"));
        }
        let changes = regions.iter().map(|&id| {
            let row = state.get(id).filter(|row| active.get(id).is_some() && (row.controlling_government_org_id.as_ref() == from
                || order.peace_cession() && row.occupation == Occupation::Occupied
                    && row.controlling_government_org_id.as_ref() == Some(to) && self.civil_title(active, id) == from.map(String::as_str)))
                .ok_or_else(|| invalid(format!("administrative ID {} has a different controller or is absent", id.index())))?;
            Ok(TerritorialDelta {
                admin_id: id,
                previous_controller: row.controlling_government_org_id.clone(),
                previous_occupation: row.occupation,
                controller: to.clone(),
                occupation: order.occupation,
            })
        }).collect::<io::Result<Vec<_>>>()?;

        let table = Arc::make_mut(state);
        for change in &changes {
            if order.peace_transfer() {
                table.settle_control(change.admin_id, from.expect("bilateral transfer"), &change.controller);
            } else {
                table.set_control(change.admin_id, &change.controller, change.occupation);
            }
        }
        if let Some(seed) = founded {
            self.founded.insert(seed.id.clone(), PoliticalOrganization {
                identity: seed.clone(),
                opening_polity_id: None,
                predecessor: from.cloned(),
                founded_minute: minute,
            });
        }
        if let TerritorialChange::Merge { from, into } = &order.change {
            self.successors.insert(from.clone(), into.clone());
            table.retire_government(from);
        }
        Ok(self.record(TerritorialEvent {
            order, minute, battle_controls_before: table.battle_control_count(), rejected: false, changes,
        }))
    }

    fn record(&mut self, event: TerritorialEvent) -> usize {
        let index = self.events.len();
        self.by_id.insert(event.order.id.clone(), index);
        self.events.push(event);
        index
    }

    fn apply_due(
        &mut self, directory: &OrganizationDirectory, active: &AdminStateTable,
        state: &mut Arc<AdminStateTable>, order: TerritorialOrder, minute: i64,
    ) -> usize {
        match self.apply(directory, active, state, order.clone(), minute) {
            Ok(index) => index,
            Err(_) => self.record(TerritorialEvent {
                order, minute, battle_controls_before: state.battle_control_count(), rejected: true, changes: Vec::new(),
            }),
        }
    }
}

impl TerritorialOrder {
    fn peace_cession(&self) -> bool {
        self.occupation == Occupation::Unoccupied && matches!(self.change, TerritorialChange::Transfer { .. })
            && self.id.starts_with("diplomacy:cession:")
    }
    fn peace_transfer(&self) -> bool {
        self.peace_cession() || self.occupation == Occupation::Unoccupied && matches!(self.change, TerritorialChange::Transfer { .. })
            && self.id.starts_with("diplomacy:return:")
    }
    fn valid(&self) -> bool {
        !self.id.trim().is_empty() && self.id.len() <= 240 && self.occupation != Occupation::Unknown
    }
}

fn restore_battle_controls(
    state: &mut Arc<AdminStateTable>, battles: &[&BattleControlChange], through: usize,
    mut earliest: i64, latest: i64, affected: &mut BTreeSet<AdminId>,
) -> io::Result<()> {
    let outcomes = battles.get(state.battle_control_count()..through)
        .ok_or_else(|| invalid("invalid territorial battle order"))?;
    for change in outcomes {
        let minute = change.at.total_minutes;
        if !(earliest..=latest).contains(&minute) || !AdminStateTable::apply_battle_control(state, change) {
            return Err(invalid("saved battle control disagrees with territorial history"));
        }
        affected.insert(change.admin_id);
        earliest = minute;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{administrative::AdministrativeOpening, formal_bootstrap::WorldBootstrap};
    use serde_json::json;

    const BRITAIN: &str = "organization:gov_british_isles_1900";
    const JAPAN: &str = "organization:gov_empire_of_japan";
    const USA: &str = "organization:gov_united_states_1900";
    const SPLINTER: &str = "organization:gov_test_successor";

    // Stable rows from the regional-2026-11-14 asset. These also let source-only
    // test environments exercise the same opening when the resource is absent.
    const AREAS: [(u16, &str, Option<&str>); 5] = [
        (1259, "administrative_region:uk_irish_administrative_county_galway", Some("state:british_isles_1900")),
        (1258, "administrative_region:uk_irish_administrative_county_clare", Some("state:british_isles_1900")),
        (4957, "modern_admin1_fallback:JPN-1860:empire_of_japan", Some("state:empire_of_japan")),
        (8964, "modern_admin1_fallback:USA-3556:united_states_1900", Some("state:united_states_1900")),
        (1558, "modern_admin1_fallback:AUS-2654:cshapes_gw_901", None),
    ];

    fn bootstrap() -> WorldBootstrap {
        let mut bootstrap = WorldBootstrap::load().unwrap();
        if bootstrap.administrative_opening.initial.is_empty() {
            let mut opening = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
                "admin": AREAS.map(|(id, region, _)| json!({"id": region, "admin_id": id})),
                "admin_state": AREAS.iter().filter_map(|(id, region, legal)| Some(json!({
                    "admin_id": id, "region_id": region, "state": {"legal_polity_id": legal.as_ref()?},
                }))).collect::<Vec<_>>(),
            })).unwrap()).unwrap();
            let governments = &bootstrap.organization_directory.governments;
            opening.bind_opening_governments(|polity| governments.for_polity(polity), |id| governments.contains(id)).unwrap();
            bootstrap.administrative_opening = Arc::new(opening);
        }
        bootstrap
    }

    #[test]
    fn issue313_commits_cross_continent_control_and_replays_saved_schedule() {
        let bootstrap = bootstrap();
        let [galway, clare, tokyo, washington, sydney] = AREAS.map(|(id, _, _)| AdminId::from_pixel(id).unwrap());
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let opening = Arc::clone(world.administration());
        let anchors = [galway, tokyo, washington].map(|id| world.district_government_scaffold(id).unwrap().anchor);
        for (id, controller) in [(galway, BRITAIN), (clare, BRITAIN), (tokyo, JAPAN), (washington, USA)] {
            assert_eq!(opening.get(id).unwrap().controlling_government_org_id.as_deref(), Some(controller));
            assert_eq!(world.district_government_scaffold(id).unwrap().organization, controller);
            assert_eq!(world.political_organization(controller).unwrap().identity.kind, PoliticalOrganizationKind::Government);
        }
        let transfer = |id: &str, regions: BTreeSet<AdminId>, from: &str, to: &str| TerritorialOrder {
            id: id.into(), change: TerritorialChange::Transfer { regions, from: from.into(), to: to.into() },
            occupation: Occupation::Occupied,
        };
        let invalid = transfer("stale", [galway, tokyo].into(), BRITAIN, USA);
        assert!(world.apply_territorial_order(invalid).is_err());
        assert!(Arc::ptr_eq(&opening, world.administration()));

        let initialize = TerritorialOrder {
            id: "settle-sydney".into(),
            change: TerritorialChange::Initialize { regions: [sydney].into(), controller: InitialController::Existing(BRITAIN.into()) },
            occupation: Occupation::Unoccupied,
        };
        assert!(opening.get(sydney).unwrap().controlling_government_org_id.is_none());
        world.apply_territorial_order(initialize.clone()).unwrap();
        world.apply_territorial_order(initialize).unwrap();
        assert_eq!(world.territorial_events().len(), 1);
        world.apply_territorial_order(transfer("tokyo", [tokyo].into(), JAPAN, BRITAIN)).unwrap();
        world.apply_territorial_order(transfer("washington", [washington].into(), USA, BRITAIN)).unwrap();
        let split = TerritorialOrder {
            id: "breakaway".into(),
            change: TerritorialChange::Secede {
                regions: [galway, tokyo, washington].into(), from: BRITAIN.into(),
                founded: PoliticalOrganizationSeed {
                    id: SPLINTER.into(), name: "Test successor".into(), kind: PoliticalOrganizationKind::Warlord,
                },
            },
            occupation: Occupation::Occupied,
        };
        world.schedule_territorial_order(5, split.clone()).unwrap();
        world.schedule_territorial_order(5, split.clone()).unwrap();
        world.schedule_territorial_order(12, TerritorialOrder {
            id: "reunification".into(),
            change: TerritorialChange::Merge { from: SPLINTER.into(), into: JAPAN.into() },
            occupation: Occupation::Occupied,
        }).unwrap();
        assert!(world.apply_territorial_order(split).is_err());
        world.select_administrative_commodity("bread");
        let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        let markets = Arc::clone(world.administration());
        world.advance_migrated_domains(5, &BTreeMap::new()).unwrap();
        assert_eq!(world.territorial_events().last().unwrap().minute, 5);
        for (id, anchor) in [galway, tokyo, washington].into_iter().zip(anchors) {
            let row = world.administration().get(id).unwrap();
            assert_eq!(row.controlling_government_org_id.as_deref(), Some(SPLINTER));
            assert_eq!(world.district_government_scaffold(id).unwrap().anchor, anchor);
            assert_eq!(row.legal_polity_id, opening.get(id).unwrap().legal_polity_id);
            assert_eq!(row.commodity, markets.get(id).unwrap().commodity);
            assert_eq!(row.occupation, Occupation::Occupied);
        }
        assert_eq!(world.political_organization(SPLINTER).unwrap().predecessor.as_deref(), Some(BRITAIN));
        assert_eq!(world.administration().get(clare).unwrap().controlling_government_org_id.as_deref(), Some(BRITAIN));
        world.advance_migrated_domains(10, &BTreeMap::new()).unwrap();
        assert_eq!(world.territorial_events().last().unwrap().minute, 12);
        assert_eq!(world.territorial_events().last().unwrap().changes.len(), 3);
        assert_eq!(world.political_successor(SPLINTER), Some(JAPAN));
        assert!(world.apply_territorial_order(transfer("retired", [tokyo].into(), JAPAN, SPLINTER)).is_err());
        let slot = world.snapshot();
        let restored = bootstrap.restore_native(serde_json::from_value(slot.clone()).unwrap()).unwrap();
        for (id, anchor) in [galway, tokyo, washington].into_iter().zip(anchors) {
            assert_eq!(restored.administration().get(id).unwrap().controlling_government_org_id.as_deref(), Some(JAPAN));
            assert_eq!(restored.district_government_scaffold(id).unwrap().anchor, anchor);
        }
        let mut corrupt = slot;
        corrupt["admin_state"].as_array_mut().unwrap().iter_mut().find(|row| row["admin_id"] == 1259).unwrap()
            ["state"]["controlling_government_org_id"] = json!(USA);
        assert!(bootstrap.restore_native(serde_json::from_value(corrupt).unwrap()).is_err());
    }

    #[test]
    fn organization_diplomacy_peace_cession_commits_to_admin_state_and_round_trips_native_slot() {
        use crate::formal_bootstrap::organization_diplomacy::{Conflict, DiplomaticAction::*, DiplomaticOrder, TreatyKind};
        use crate::formal_save::{read_native_slot, write_native_slot};
        let bootstrap = bootstrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let tokyo = AdminId::from_pixel(4957).unwrap();
        let washington = AdminId::from_pixel(8964).unwrap();
        let order = |id: String, decision| DiplomaticOrder {
            id, issuer: JAPAN.into(), counterparty: USA.into(), decision,
        };
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), DeclareWar)).unwrap();
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), Conclude { treaty: TreatyKind::Embargo, until_day: None })).unwrap();
        assert!(world.regional_trade_restrictions(tokyo, washington).unwrap().embargo);
        assert!(!world.regional_trade_restrictions(washington, tokyo).unwrap().embargo);
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), Armistice { until_day: None })).unwrap();

        let before = Arc::clone(world.administration());
        let events = world.diplomatic_events().len();
        assert!(world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), MakePeace { cede: [tokyo, washington].into() })).is_err());
        assert!(Arc::ptr_eq(&before, world.administration()));
        assert_eq!(world.diplomatic_events().len(), events);
        assert_eq!(world.bilateral_relation(JAPAN, USA).unwrap().conflict, Conflict::Armistice { until_day: None });

        let peace = order(world.next_diplomatic_order_id(), MakePeace { cede: [tokyo].into() });
        world.apply_diplomatic_order(peace.clone()).unwrap();
        let after = world.administration().get(tokyo).unwrap();
        assert_eq!(after.controlling_government_org_id.as_deref(), Some(USA));
        assert_eq!(after.legal_polity_id, before.get(tokyo).unwrap().legal_polity_id);
        assert_eq!(after.occupation, Occupation::Unoccupied);
        assert!(!world.regional_trade_restrictions(tokyo, washington).unwrap().embargo);
        assert!(world.trade_restrictions(JAPAN, USA).unwrap().embargo,
            "peace changes military access, not an unterminated economic sanction");

        let path = std::env::temp_dir().join(format!("wwo-diplomatic-cession-{}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        let saved = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(&path).unwrap();
        let mut restored = saved.unwrap();
        restored.apply_diplomatic_order(peace).unwrap();
        assert_eq!(restored.territorial_events().len(), 1);
        assert_eq!(restored.diplomatic_events().len(), events + 1);
        assert_eq!(restored.bilateral_relation(JAPAN, USA).unwrap().conflict, Conflict::Peace);
        assert_eq!(restored.administration().get(tokyo).unwrap().controlling_government_org_id.as_deref(), Some(USA));
        let mut corrupt = restored.snapshot();
        corrupt["diplomacy_checkpoint"]["log"][events]["order"]["decision"]["cede"] = json!([8964]);
        assert!(bootstrap.restore_native(serde_json::from_value(corrupt).unwrap()).is_err());
    }

    #[test]
    fn issue313_preserves_battle_order_and_rejects_a_stale_scheduled_transfer() {
        use crate::military_grid::MilitaryCell;
        let bootstrap = bootstrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let tokyo = AdminId::from_pixel(4957).unwrap();
        let transfer = |id: &str, from: &str, to: &str| TerritorialOrder {
            id: id.into(), change: TerritorialChange::Transfer { regions: [tokyo].into(), from: from.into(), to: to.into() },
            occupation: Occupation::Occupied,
        };
        world.apply_territorial_order(transfer("first", JAPAN, BRITAIN)).unwrap();
        world.schedule_territorial_order(5, transfer("scheduled", BRITAIN, JAPAN)).unwrap();
        let battle = BattleControlChange {
            admin_id: tokyo,
            objective: MilitaryCell::at([139.69, 35.69], 1).unwrap(),
            at: world.clock().snapshot(),
            previous_government_org_id: BRITAIN.into(),
            controlling_government_org_id: USA.into(),
        };
        assert!(AdminStateTable::apply_battle_control(&mut world.administrative_state, &battle));
        world.apply_territorial_order(transfer("after-battle", USA, JAPAN)).unwrap();
        world.advance_migrated_domains(5, &BTreeMap::new()).unwrap();
        let [first, next, stale] = world.territorial_events() else { panic!("missing territorial history") };
        assert_eq!((first.battle_controls_before, next.battle_controls_before), (0, 1));
        assert!(stale.rejected && stale.changes.is_empty());
        let saves = world.snapshot();
        let mut restored = bootstrap.create("british_isles_1900").unwrap();
        restored.clock = world.clock();
        restored.organization_members = serde_json::from_value(saves["organization_members"].clone()).unwrap();
        let rows = serde_json::from_value(saves["admin_state"].clone()).unwrap();
        restored.restore_territory(rows, std::iter::once(&battle)).unwrap();
        assert_eq!(restored.administration().get(tokyo).unwrap().controlling_government_org_id.as_deref(), Some(JAPAN));
        assert!(restored.territorial_events().last().unwrap().rejected);
    }
}

impl InitialWorld {
    /// Stage cession plus both directions of restitution together. An invalid
    /// cession cannot leave the other districts or tax collectors half-transferred.
    pub(in crate::formal_bootstrap) fn settle_peace_territory(&mut self, parties: &[String; 2], id: &str,
        cession: Option<TerritorialOrder>) -> io::Result<[BTreeSet<AdminId>; 2]> {
        let initial = &self.administrative_opening.initial;
        let members = &mut self.organization_members;
        let ceded = cession.as_ref().and_then(|t| match &t.change { TerritorialChange::Transfer { regions, .. } => Some(regions), _ => None });
        if ceded.is_some_and(|regions| regions.iter().any(|&d| self.administrative_state.get(d)
            .is_some_and(|s| s.occupation == Occupation::Occupied && members.territory.civil_title(initial, d) != Some(parties[0].as_str())))) {
            return Err(invalid("peace cannot cede occupied territory belonging to a third party"));
        }
        let mut returned = [BTreeSet::new(), BTreeSet::new()];
        for (district, state) in self.administrative_state.occupied_districts() {
            if ceded.is_some_and(|ids| ids.contains(&district)) { continue; }
            let Some(side) = parties.iter().position(|p| Some(p) == state.controlling_government_org_id.as_ref()) else { continue };
            if members.territory.civil_title(initial, district) == Some(parties[1-side].as_str()) {
                returned[side].insert(district);
            }
        }
        let mut withdrawals = returned.clone();
        if let Some(regions) = ceded { withdrawals[0].extend(regions); }
        for side in 0..2 {
            withdrawals[side].extend(self.administrative_state.controlled_by(&parties[1-side]).filter(|&id|
                self.administrative_state.get(id).is_some_and(|r| r.occupied_sites.iter().any(|(_, who)| who == &parties[side]))
                    && !ceded.is_some_and(|r| side == 1 && r.contains(&id))));
        }
        let orders = cession.into_iter().chain(returned.into_iter().enumerate().filter(|(_, r)| !r.is_empty())
            .map(|(side, regions)| TerritorialOrder { id: format!("diplomacy:return:{side}:{id}"), occupation: Occupation::Unoccupied,
                change: TerritorialChange::Transfer { regions, from: parties[side].clone(), to: parties[1-side].clone() } }));
        let mut orders = orders.peekable();
        if orders.peek().is_some() {
            let mut next = members.territory.clone();
            let mut state = Arc::clone(&self.administrative_state);
            let start = next.events.len();
            for order in orders {
                if next.by_id.contains_key(&order.id) || members.territorial_schedule.values().flatten().any(|p| p.id == order.id) {
                    return Err(invalid("peace territorial outcome ID already in use"));
                }
                next.apply(&self.organization_directory, initial, &mut state, order, self.clock.snapshot().total_minutes)?;
            }
            let end = next.events.len();
            if next.events[start].order.peace_cession() {
                self.close_ceded_works(&next.events[start])?;
            }
            self.organization_members.territory = next;
            self.administrative_state = state;
            self.refresh_crisis_response_governments();
            self.refresh_transport_technology();
            for index in start..end { self.report_territory(index); }
        }
        AdminStateTable::withdraw_bilateral_sites(&mut self.administrative_state, parties);
        Ok(withdrawals)
    }
    pub fn controlling_polities(&self) -> BTreeMap<String, String> {
        self.organization_directory.governments.by_polity.iter()
            .map(|(polity, government)| (government.clone(), polity.clone())).collect()
    }

    pub fn political_organization(&self, id: &str) -> Option<&PoliticalOrganization> {
        self.organization_members.territory.founded.get(id)
            .or_else(|| self.organization_directory.governments.rows.get(id))
    }

    pub(in crate::formal_bootstrap) fn government_roster(&self) -> impl Iterator<Item = &PoliticalOrganization> {
        self.organization_directory.governments.rows.values().chain(self.organization_members.territory.founded.values())
    }

    pub fn political_successor(&self, id: &str) -> Option<&str> {
        self.organization_members.territory.successors.get(id).map(String::as_str)
    }

    fn retire_merged_office(&mut self, index: usize) {
        let TerritorialChange::Merge { from, .. } =
            &self.organization_members.territory.events[index].order.change else { return };
        if let Ok(id) = super::super::market_party::OrgId::new(from) {
            self.org_registry.offices.0.remove(&id);
            self.character_engine.pool.active.remove(from);
            self.retire_merged_mandate(&id);
        }
    }

    /// Append-only, in commit order, including multiple outcomes in the same minute.
    pub fn territorial_events(&self) -> &[TerritorialEvent] {
        &self.organization_members.territory.events
    }

    /// Shared commit entry for simulation and external event producers.
    pub fn apply_territorial_order(&mut self, order: TerritorialOrder) -> io::Result<&TerritorialEvent> {
        let minute = self.clock.snapshot().total_minutes;
        let members = &mut self.organization_members;
        if members.territorial_schedule.values().flatten().any(|pending| pending.id == order.id) {
            return Err(invalid("territorial event ID is already scheduled"));
        }
        let previous = members.territory.events.len();
        let index = members.territory.apply(
            &self.organization_directory, &self.administrative_opening.initial, &mut self.administrative_state, order, minute,
        )?;
        self.refresh_crisis_response_governments();
        self.refresh_transport_technology();
        if index == previous {
            self.retire_merged_office(index);
            self.report_territory(index);
        }
        Ok(&self.organization_members.territory.events[index])
    }

    /// Admit an outcome through the same predicates using the projected political state.
    pub fn schedule_territorial_order(&mut self, minute: i64, order: TerritorialOrder) -> io::Result<()> {
        let members = &mut self.organization_members;
        let mut schedule = members.territorial_schedule.clone();
        let orders = schedule.entry(minute).or_default();
        if orders.contains(&order) { return Ok(()); }
        let id = order.id.clone();
        orders.push(order);
        members.territory.clone().validate_schedule(
            &self.organization_directory, &self.administrative_opening.initial, Arc::clone(&self.administrative_state),
            &schedule, self.clock.snapshot().total_minutes, Some(&id),
        )?;
        members.territorial_schedule = schedule;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn next_territorial_minute(&self) -> Option<i64> {
        self.organization_members.territorial_schedule.first_key_value().map(|(&minute, _)| minute)
    }

    pub(in crate::formal_bootstrap) fn apply_scheduled_territorial_orders(&mut self) {
        let minute = self.clock.snapshot().total_minutes;
        let members = &mut self.organization_members;
        if let Some(orders) = members.territorial_schedule.remove(&minute) {
            let first = members.territory.events.len();
            for order in orders {
                members.territory.apply_due(
                    &self.organization_directory, &self.administrative_opening.initial,
                    &mut self.administrative_state, order, minute,
                );
            }
            let end = members.territory.events.len();
            self.refresh_crisis_response_governments();
            for i in first..end {
                self.retire_merged_office(i);
                self.report_territory(i);
            }
            self.refresh_transport_technology();
        }
    }

    /// A checkpointed slot persists the current administrative rows. Earlier
    /// province flips no longer carry combat rosters solely to regenerate those
    /// rows. The cumulative count per district is finite, and keeps the civic
    /// order cursors meaningful without storing one entry per flip.
    pub(in crate::formal_bootstrap) fn restore_territory_checkpoint(
        &mut self, records: Vec<AdminStateRecord>, counts: BTreeMap<AdminId, usize>,
    ) -> io::Result<()> {
        if counts.is_empty() {
            // Every civic order is still fully replayable when no battle changed control.
            return self.restore_territory(records, std::iter::empty());
        }
        let saved = std::mem::take(&mut self.organization_members.territory);
        let directory = &self.organization_directory;
        let opening = &self.administrative_opening.initial;
        let mut projected = Arc::clone(opening);
        let mut history = TerritorialHistory::default();
        let now = self.clock.snapshot().total_minutes;
        if !Arc::make_mut(&mut projected).restore_battle_control_counts(counts) {
            return Err(invalid("invalid district control checkpoint counters"));
        }
        let mut minute = 0;
        let mut battle_cursor = 0;
        for event in saved.events {
            if !(minute..=now).contains(&event.minute) || !event.order.valid()
                || history.by_id.contains_key(&event.order.id)
                || !(battle_cursor..=projected.battle_control_count()).contains(&event.battle_controls_before)
            {
                return Err(invalid("invalid checkpointed civic order chronology"));
            }
            minute = event.minute;
            battle_cursor = event.battle_controls_before;
            if event.rejected {
                if !event.changes.is_empty() { return Err(invalid("rejected civic order has effects")); }
                history.record(event);
                continue;
            }

            let (regions, from, to, founded) = match &event.order.change {
                TerritorialChange::Initialize { regions, controller } => match controller {
                    InitialController::Existing(to) => (Some(regions), None, to, None),
                    InitialController::Founded(seed) => (Some(regions), None, &seed.id, Some(seed)),
                },
                TerritorialChange::Transfer { regions, from, to } => (Some(regions), Some(from), to, None),
                TerritorialChange::Secede { regions, from, founded } =>
                    (Some(regions), Some(from), &founded.id, Some(founded)),
                TerritorialChange::Merge { from, into } => (None, Some(from), into, None),
            };
            let new_identity = match founded {
                Some(seed) => seed.id.strip_prefix("organization:gov_").is_some_and(local_id)
                    && seed.id.len() <= 240 && !seed.name.trim().is_empty() && seed.name.len() <= 240
                    && !directory.rows.contains_key(to) && !directory.governments.contains(to)
                    && !history.founded.contains_key(to),
                None => history.active(&directory.governments, to),
            };
            let changes: BTreeSet<_> = event.changes.iter().map(|change| change.admin_id).collect();
            let known_exclusion = |id: AdminId| !projected.battle_control_by_district().contains_key(&id);
            if !new_identity || from.is_some_and(|old| old == to || !history.active(&directory.governments, old))
                || changes.is_empty() || event.changes.len() != changes.len()
                || !event.changes.windows(2).all(|w| w[0].admin_id < w[1].admin_id)
                || regions.is_some_and(|r| *r != changes)
                || from.is_some_and(|old| match &event.order.change {
                    TerritorialChange::Merge { .. } => projected.controlled_by(old)
                        .any(|id| known_exclusion(id) && !changes.contains(&id)),
                    TerritorialChange::Secede { .. } =>
                        !projected.controlled_by(old).any(|id| !changes.contains(&id))
                        && !projected.battle_control_by_district().keys().any(|id| !changes.contains(id)),
                    _ => false,
                })
                || event.changes.iter().any(|change| (change.previous_controller.as_ref() != from
                    && !(event.order.peace_cession() && change.previous_occupation == Occupation::Occupied
                        && change.previous_controller.as_ref() == Some(to) && history.civil_title(opening, change.admin_id) == from.map(String::as_str)))
                    || Some(&change.controller) != Some(to) || change.occupation != event.order.occupation
                    || opening.get(change.admin_id).is_none()
                    || known_exclusion(change.admin_id) && projected.get(change.admin_id).is_none_or(|row|
                        row.controlling_government_org_id != change.previous_controller || row.occupation != change.previous_occupation))
            {
                return Err(invalid("invalid checkpointed civic order effects"));
            }

            let rows = Arc::make_mut(&mut projected);
            for change in &event.changes {
                if event.order.peace_transfer() {
                    rows.settle_control(change.admin_id, from.expect("bilateral transfer"), &change.controller);
                } else {
                    rows.set_control(change.admin_id, &change.controller, change.occupation);
                }
            }
            if let Some(seed) = founded {
                history.founded.insert(seed.id.clone(), PoliticalOrganization {
                    identity: seed.clone(), opening_polity_id: None,
                    predecessor: from.cloned(), founded_minute: minute,
                });
            }
            if let TerritorialChange::Merge { from, into } = &event.order.change {
                history.successors.insert(from.clone(), into.clone());
                rows.retire_government(from);
            }
            history.record(event);
        }
        let mut remaining: BTreeSet<_> = projected.battle_control_by_district().keys().copied().collect();
        for record in &records {
            let expected = projected.get(record.admin_id)
                .ok_or_else(|| invalid("control checkpoint references an unknown district"))?;
            if remaining.remove(&record.admin_id) {
                let Some(owner) = record.state.controlling_government_org_id.as_deref() else {
                    return Err(invalid("a captured district lacks a controller"));
                };
                if record.state.occupation == Occupation::Unknown || history.successors.contains_key(owner)
                    || (!history.active(&directory.governments, owner) && !opening.has_controller(owner))
                {
                    return Err(invalid("a captured district has invalid current authority"));
                }
            } else if expected.controlling_government_org_id != record.state.controlling_government_org_id
                || expected.occupation != record.state.occupation
            {
                return Err(invalid("an untouched district disagrees with civic history"));
            }
        }
        if !remaining.is_empty() {
            return Err(invalid("captured districts lack current state"));
        }
        let state = Arc::new(self.administrative_opening.merge(&projected, records)?);
        if !self.organization_members.territorial_schedule.is_empty() {
            history.clone().validate_schedule(
                directory, opening, Arc::clone(&state), &self.organization_members.territorial_schedule, now, None,
            )?;
        }
        self.administrative_state = state;
        self.administrative_markets = None;
        self.organization_members.territory = history;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn restore_territory<'a>(
        &mut self, mut records: Vec<AdminStateRecord>, battles: impl Iterator<Item = &'a BattleControlChange>,
    ) -> io::Result<()> {
        let saved = std::mem::take(&mut self.organization_members.territory);
        let mut replay = Arc::clone(&self.administrative_opening.initial);
        let mut history = TerritorialHistory::default();
        let battles: Vec<_> = battles.collect();
        let minute = self.clock.snapshot().total_minutes;
        let mut previous = 0;
        let mut affected = BTreeSet::new();
        for event in saved.events {
            if !(previous..=minute).contains(&event.minute) || !event.order.valid() || history.by_id.contains_key(&event.order.id) {
                return Err(invalid("invalid saved territorial event chronology"));
            }
            restore_battle_controls(&mut replay, &battles, event.battle_controls_before, previous, event.minute, &mut affected)?;
            let index = history.apply_due(
                &self.organization_directory, &self.administrative_opening.initial, &mut replay, event.order, event.minute,
            );
            let restored = &history.events[index];
            if restored.rejected != event.rejected || restored.changes != event.changes {
                return Err(invalid("saved territorial outcome differs from its replay"));
            }
            affected.extend(restored.changes.iter().map(|change| change.admin_id));
            previous = event.minute;
        }
        restore_battle_controls(&mut replay, &battles, battles.len(), previous, minute, &mut affected)?;
        for record in &mut records {
            let expected = replay.get(record.admin_id);
            let required = affected.remove(&record.admin_id);
            if required || record.state.controlling_government_org_id.is_some() {
                if !expected.is_some_and(|row| row.controlling_government_org_id == record.state.controlling_government_org_id
                    && row.occupation == record.state.occupation)
                {
                    return Err(invalid("saved administrative control disagrees with its territorial events"));
                }
            } else if let Some(row) = expected {
                // Old slots stored administrative rows before opening governments were bound.
                record.state.controlling_government_org_id = row.controlling_government_org_id.clone();
                record.state.occupation = row.occupation;
            }
        }
        if !affected.is_empty() {
            return Err(invalid("saved territorial events lack administrative state"));
        }
        self.administrative_state = Arc::new(self.administrative_opening.merge(&replay, records)?);
        if !self.organization_members.territorial_schedule.is_empty() {
            history.clone().validate_schedule(
                &self.organization_directory, &self.administrative_opening.initial, Arc::clone(&self.administrative_state),
                &self.organization_members.territorial_schedule, minute, None,
            )?;
        }
        self.administrative_markets = None;
        self.organization_members.territory = history;
        Ok(())
    }
}
