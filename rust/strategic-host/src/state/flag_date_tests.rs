use super::*;
use crate::{flag_territory::TerritoryFrames, map_release};
use std::{fs, path::PathBuf};
use wwo_map_lab::{
    formal_bootstrap::{InitialWorld, WorldBootstrap},
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};

struct Slot(PathBuf);

impl Drop for Slot {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

fn projection(world: &World, visuals: &PoliticalVisuals, native: &InitialWorld) -> (Vec<String>, Vec<u8>, Vec<u8>) {
    let calendar = native.clock().current_date();
    let date = format!("{:04}-{:02}-{:02}", calendar.year, calendar.month, calendar.day);
    let mut state = State::new(world);
    // The map consumes these same authoritative fields in the native host.
    state.admin_state = Arc::clone(native.administration());
    state.government_display = native.controlling_polities();
    state.date = Date::new(calendar.year.try_into().unwrap(), calendar.month, calendar.day);
    let palette = state.palette(world, &date, visuals, &EmploymentReference::default(), &mut TerritoryFrames::default());
    let uniforms = visuals.uniforms(&date);
    let mut visible = Vec::new();
    assert!(World::active_politics(&date));
    for (index, polity) in world.polities.iter().enumerate() {
        assert!(polity.active(&date), "{} disappeared on {date}", polity.id);
        assert!(visuals.record(index).active(&date), "{} lost its flag on {date}", polity.id);
        assert_eq!(palette[(index + 1) * 4 + 3], 255, "{} lost its political palette entry", polity.id);
        assert!(bytemuck::bytes_of(&uniforms[index + 1]).iter().any(|byte| *byte != 0),
            "{} lost its flag shader uniform", polity.id);
        visible.push(polity.id.clone());
    }
    (visible, bytemuck::cast_slice(&uniforms).to_vec(), palette)
}

#[test]
fn real_catalog_flags_survive_1901_midnight_and_native_slots() {
    let installed_data = std::env::var_os("WWO_DATA_DIR").map(PathBuf::from);
    let map_data = installed_data.clone()
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../data"));
    let root = map_release::root(&map_data);
    let map = map_release::open(&root).unwrap();
    let flags = PoliticalVisuals::open(&root, &map).unwrap();
    // CI restores map packs under rust/data; the versioned population manifest
    // and opening inputs live in the repository's separate data directory.
    let opening_data = installed_data
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"));
    let bootstrap = WorldBootstrap::load_from(&opening_data).unwrap();
    let slot = Slot(std::env::temp_dir().join(format!("wwo-flags-year-boundary-{}.json", std::process::id())));
    let mut native = bootstrap.create("empire_of_japan").unwrap();
    let date = native.clock().current_date();
    assert_eq!((date.year, date.month, date.day, date.hour, date.minute), (1900, 1, 1, 0, 0));
    let initial = projection(&map, &flags, &native);
    assert!(!initial.0.is_empty());

    // Reach the boundary through the formal daily settlement path. The regression
    // never edits clocks or settlement cursors to manufacture a late-year save.
    let remaining = 365 * MINUTES_PER_DAY - 1 - native.clock().snapshot().total_minutes;
    native.advance_migrated_domains(remaining, &BTreeMap::new()).unwrap();
    let date = native.clock().current_date();
    assert_eq!((date.year, date.month, date.day, date.hour, date.minute), (1900, 12, 31, 23, 59));
    let december = projection(&map, &flags, &native);
    assert_eq!(initial.0, december.0);
    assert_eq!(initial.1, december.1);

    // Verify the actual midnight render transition before save IO, so a storage
    // failure cannot prevent this regression from exercising the date boundary.
    native.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
    let date = native.clock().current_date();
    assert_eq!((date.year, date.month, date.day, date.hour, date.minute), (1901, 1, 1, 0, 0));
    let january = projection(&map, &flags, &native);
    assert_eq!(december.0, january.0);
    assert_eq!(december.1, january.1);

    let january_clock = native.clock();
    let january_controllers = native.controlling_polities();
    write_native_slot(&slot.0, &native).unwrap();
    let slot_bytes = fs::metadata(&slot.0).unwrap().len();
    println!("1901-01-01 native slot: {slot_bytes} bytes");
    drop(native);
    let reloaded = read_native_slot(&slot.0, &bootstrap).unwrap_or_else(|error| {
        panic!("reload genuine 1901-01-01 00:00 native slot ({slot_bytes} bytes): {error}");
    });
    let reopened_map = map_release::open(&root).unwrap();
    let reopened_flags = PoliticalVisuals::open(&root, &reopened_map).unwrap();
    assert_eq!(reloaded.clock(), january_clock);
    assert_eq!(reloaded.controlling_polities(), january_controllers);
    assert_eq!(january, projection(&reopened_map, &reopened_flags, &reloaded));
}
