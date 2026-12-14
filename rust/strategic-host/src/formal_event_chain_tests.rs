//! Data-only event expansion tests. These clocks sample decision windows;
//! they do not claim a full 26-year economic/population simulation.
use super::*;
use super::super::WorldBootstrap;
use crate::administrative::AdministrativeOpening;
use serde_json::json;
use std::sync::Arc;

fn admin_registry() -> BTreeMap<String, u16> {
    serde_json::from_slice(include_bytes!("../../../data/world_map/historical/admin_id_registry.json")).unwrap()
}

fn founded(change: &TerritorialChange) -> Option<&str> {
    use super::super::organization_registration::InitialController;
    match change {
        TerritorialChange::Secede { founded, .. } => Some(&founded.id),
        TerritorialChange::Initialize { controller: InitialController::Founded(seed), .. } => Some(&seed.id),
        _ => None,
    }
}

#[test]
fn wave1_b_catalogue_ids_and_topology() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create("empire_of_japan").unwrap();
    let defs = catalogue().unwrap();
    assert!(defs.len() >= 394, "incomplete Wave 1-B catalogue");
    let admin: BTreeSet<_> = admin_registry().values().copied().collect();
    let mut new_orgs = BTreeSet::new();
    for def in defs.values() {
        for opt in &def.options {
            if let Effect::Territory { change, .. } = &opt.effect {
                if let Some(id) = founded(change) {
                    assert!(new_orgs.insert(id));
                    assert!(world.political_organization(id).is_none());
                }
            }
        }
    }
    let known_org = |id: &str| world.organization(id).is_some()
        || world.political_organization(id).is_some() || new_orgs.contains(id);
    for def in defs.values() {
        for cond in &def.conditions {
            match cond {
                Condition::Controller { admin: id, government } => {
                    assert!(admin.contains(&(id.index() as u16)), "{}", def.id);
                    if let Some(gov) = government { assert!(known_org(gov), "{gov}"); }
                }
                Condition::OrganizationActive { id } => assert!(known_org(id), "{id}"),
                Condition::PersonAlive { id, .. } => assert!(world.person(id).is_some(), "{id}"),
                Condition::Chosen { event, option } => assert!(defs[event].option(option).is_some()),
            }
        }
        for opt in &def.options {
            match &opt.effect {
                Effect::Procurement { organization, good, .. } => {
                    let org = world.organization(organization).expect("registered purchaser");
                    assert!(org.firm.is_some());
                    assert!(world.macro_economy.markets()[&org.unit].commodities.contains_key(good));
                }
                Effect::MarketReserve { unit, .. } => assert!(world.macro_economy.markets().contains_key(unit)),
                Effect::Territory { change, .. } => {
                    match change {
                        TerritorialChange::Initialize { regions, .. } => {
                            assert!(regions.iter().all(|i| admin.contains(&(i.index() as u16))));
                        }
                        TerritorialChange::Transfer { regions, from, to } => {
                            assert!(regions.iter().all(|i| admin.contains(&(i.index() as u16))));
                            assert!(known_org(from) && known_org(to));
                        }
                        TerritorialChange::Secede { regions, from, .. } => {
                            assert!(regions.iter().all(|i| admin.contains(&(i.index() as u16))));
                            assert!(known_org(from));
                        }
                        TerritorialChange::Merge { from, into } => assert!(known_org(from) && known_org(into)),
                    }
                }
                Effect::Record => (),
            }
        }
    }
    fn visit<'a>(id: &'a str, defs: &'a Catalogue, active: &mut BTreeSet<&'a str>, done: &mut BTreeSet<&'a str>) {
        if done.contains(id) { return; }
        assert!(active.insert(id), "cycle at {id}");
        for c in &defs[id].conditions {
            if let Condition::Chosen { event, .. } = c {
                assert!(defs[event].first_day <= defs[id].last_day);
                visit(event, defs, active, done);
            }
        }
        active.remove(id);
        done.insert(id);
    }
    let (mut active, mut done) = (BTreeSet::new(), BTreeSet::new());
    for id in defs.keys() { visit(id, defs, &mut active, &mut done); }
    assert_eq!(done.len(), defs.len());
}

#[test]
fn wave1_b_native_loads_394_events_and_covers_opening_polities() {
    let world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
    let source: Value = serde_json::from_slice(include_bytes!(
        "../../../data/world_map/historical/events_1900.json"
    )).unwrap();
    let rows = source["events"].as_array().unwrap();
    assert_eq!(world.historical_events.defs.len(), rows.len());
    assert!(world.historical_event_reference_diagnostics().is_empty());

    // Catalogue coverage, not day-one occurrences. Do not count search-only links.
    let mut governments = BTreeSet::new();
    let mut markets = BTreeSet::new();
    for row in rows {
        let id = row["id"].as_str().unwrap();
        let def = world.historical_event_definition(id).unwrap_or_else(|| panic!("missing event {id}"));
        assert_eq!(def.id, id);
        for condition in &def.conditions {
            match condition {
                Condition::OrganizationActive { id } | Condition::Controller { government: Some(id), .. } => {
                    governments.insert(id.as_str());
                }
                _ => {}
            }
        }
        for option in &def.options {
            if let Effect::MarketReserve { unit, .. } = &option.effect {
                markets.insert(unit.as_str());
            }
        }
    }

    let opening: Vec<_> = world.government_scaffolds()
        .filter(|row| row.valid_on(super::super::START_DATE)).collect();
    assert_eq!(opening.len(), 148);
    for row in opening {
        assert!(governments.contains(row.organization.as_str()) || markets.contains(row.polity.as_str()),
            "no native event link for {}", row.polity);
    }
}

fn fixture() -> WorldBootstrap {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    // Registry-backed miniature map, as in the existing formal_events fixture.
    // It is deliberately not a replacement for the release's geographic pack.
    let registry = admin_registry();
    let keys: BTreeMap<_, _> = registry.iter().map(|(k,v)| (*v,k.clone())).collect();
    let mut initial: BTreeMap<u16, Option<String>> = BTreeMap::new();
    let mut defs: Vec<_> = catalogue().unwrap().values().collect();
    defs.sort_by_key(|d| (d.first_day, &d.id));
    for def in defs {
        for opt in &def.options {
            if let Effect::Territory { change, .. } = &opt.effect {
                let (regions, from) = match change {
                    TerritorialChange::Initialize { regions, .. } => (regions, None),
                    TerritorialChange::Transfer { regions, from, .. }
                    | TerritorialChange::Secede { regions, from, .. } => (regions, Some(from)),
                    TerritorialChange::Merge { .. } => continue,
                };
                if from.is_none_or(|id| bootstrap.organization_directory.governments.contains(id)) {
                    for id in regions {
                        initial.entry(id.index() as u16).or_insert_with(|| from.map(|id| {
                            format!("state:{}", id.strip_prefix("organization:gov_").unwrap())
                        }));
                    }
                }
            }
        }
    }
    // A secession may never consume all territory of its predecessor.
    for (id, polity) in [(2648, "republic_of_colombia_1900"), (9710, "qing_empire"),
                        (9610, "mexican_republic"), (608, "russian_empire")] {
        initial.entry(id).or_insert_with(|| Some(format!("state:{polity}")));
    }
    let sweden = registry.iter().find(|(k,_)| k.starts_with("modern_admin1_fallback:SWE-")
        && k.ends_with(":sweden_norway_union")).unwrap().1;
    initial.insert(*sweden, Some("state:sweden_norway_union".into()));
    let value = json!({
        "admin": initial.keys().map(|id| json!({"admin_id":id,"id":keys[id]})).collect::<Vec<_>>(),
        "admin_state": initial.iter().map(|(id,legal)| json!({"admin_id":id,"region_id":keys[id],
            "state":{"legal_polity_id":legal}})).collect::<Vec<_>>()
    });
    let mut opening = AdministrativeOpening::decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    let governments = &bootstrap.organization_directory.governments;
    opening.bind_opening_governments(|id| governments.for_polity(id), |id| governments.contains(id)).unwrap();
    bootstrap.administrative_opening = Arc::new(opening);
    bootstrap
}

fn plan<'a>(id: &'a str, option: &'a str, defs: &'a Catalogue, choices: &mut BTreeMap<&'a str, &'a str>) {
    if let Some(old) = choices.insert(id, option) {
        assert_eq!(old, option, "incompatible test route at {id}");
        return;
    }
    for cond in &defs[id].conditions {
        if let Condition::Chosen { event, option } = cond { plan(event, option, defs, choices); }
    }
}

fn play(world: &mut InitialWorld, targets: &[(&str, &str)]) {
    let defs = catalogue().unwrap();
    let mut choices = BTreeMap::new();
    for &(id,opt) in targets { plan(id,opt,defs,&mut choices); }
    let mut done = BTreeSet::new();
    while !choices.is_empty() {
        let (&id,&opt) = choices.iter().filter(|(id,_)| defs[**id].conditions.iter().all(|c|
            !matches!(c, Condition::Chosen { event, .. } if !done.contains(event.as_str()))))
            .min_by_key(|(id,_)| (defs[**id].first_day, **id)).expect("acyclic plan");
        let def = &defs[id];
        let at = (def.first_day * MINUTES_PER_DAY).max(world.clock.snapshot().total_minutes);
        assert!(at < def.closes(), "missed window {id}");
        world.clock.advance_minutes(at - world.clock.snapshot().total_minutes).unwrap();
        world.historical_events.scanned_minute = None;
        world.open_historical_events();
        let opened = world.pending_historical_events().find(|(r,_)| r.event == id)
            .unwrap_or_else(|| panic!("route never opened {id}")).0.opened;
        world.choose_historical_event(id,opened,opt).unwrap_or_else(|e| panic!("{id}:{opt}: {e}"));
        done.insert(id);
        choices.remove(id);
    }
}

#[test]
fn wave1_b_core_territory_routes_apply_without_dangling_governments() {
    let bootstrap = fixture();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    play(&mut world, &[
        ("canton_national_government","proceed"), ("soviet_local_consolidation","proceed"),
        ("brussels_liberation","proceed"), ("versailles","proceed"),
        ("carranza_capital","proceed"), ("cuba_restored_1909","proceed"),
        ("korea_annexation","transfer"), ("panama_separation","implement"),
        ("norway_union","implement"), ("acre_handover","implement"), ("congo_annexation","handover"),
    ]);
    for (id,gov) in [(9715,"beiyang_1912"),(9707,"canton_national_1925"),
        (1121,"russian_soviet_1917"),(1120,"russian_soviet_1917"),
        (9613,"mexican_constitutionalist_1915"),(1726,"kingdom_of_belgium"),
        (561,"country_fra"),(2792,"cuba_republic_1902")] {
        let row = world.administration().get(AdminId::from_pixel(id).unwrap()).unwrap();
        assert_eq!(row.controlling_government_org_id, Some(format!("organization:gov_{gov}")));
    }
    assert!(world.territorial_events().iter().all(|event| !event.rejected));
}

#[test]
fn wave1_b_alternate_choices_gate_war_and_apply_conventionist_branch() {
    let bootstrap = fixture();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    play(&mut world, &[("july_conference","proceed"),("convention_land_branch","proceed")]);
    assert!(!world.historical_event_log().iter().any(|row| row.event == "austria_serbia_war"));
    let district = world.administration().get(AdminId::from_pixel(9613).unwrap()).unwrap();
    assert_eq!(district.controlling_government_org_id.as_deref(), Some("organization:gov_mexican_convention_1914"));
    assert!(!world.historical_event_log().iter().any(|row| row.event == "celaya"));
}
