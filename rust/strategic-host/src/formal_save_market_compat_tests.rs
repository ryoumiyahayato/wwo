//! Native save regression from the actual pre-expansion implementation and data.
// Source: a85d2404bfb230eaf0b373f956e884f7ca4fcf3a, population opening version 44.
// Generated with that commit's WorldBootstrap::load_from(data), create("country_fra"),
// advance_migrated_domains(1440, &BTreeMap::new()), and write_native_slot; the same
// historical read_native_slot then verified the clock, population and 50 markets.
// Original 3,385,404-byte native slot SHA256:
// 034059ad0e058005681a3d13eda59c06273bcd70d1aaa0fee271c33f71313e3d
use super::*;
use crate::formal_save::{field, integer, map, number, read_native_slot, tagged, write_native_slot};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const LEGACY_SLOT: &[u8] = include_bytes!("fixtures/a85d2404-day1.native.json.zst");
// Explicit additions in the 50 -> 61 market / 14 -> 72 enterprise expansion.
// These lists are fixed historical expectations, not inferred from today's opening.
const ADDED_UNITS: [&str; 11] = [
    "costa_rica_1900", "dominican_republic_1900", "ecuador_1900", "el_salvador_1900",
    "guatemala_1900", "haiti_1900", "honduras_1900", "kingdom_of_bhutan",
    "nicaragua_1900", "principality_of_montenegro", "sultanate_of_muscat_oman",
];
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
static SLOT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TestSlot(PathBuf);

impl TestSlot {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("wwo-a85d2404-{}-{}.json",
            std::process::id(), SLOT_SEQUENCE.fetch_add(1, Ordering::Relaxed))))
    }
}

impl Drop for TestSlot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("json.rust-tmp"));
    }
}

fn fixture() -> (Vec<u8>, Value) {
    let bytes = zstd::stream::decode_all(LEGACY_SLOT).expect("decode fixed historical slot");
    let header_end = bytes.iter().position(|&byte| byte == b'\n').expect("native header line");
    let snapshot = serde_json::from_slice(&bytes[header_end + 1..]).expect("historical payload JSON");
    (bytes, snapshot)
}

fn entries(value: &Value) -> BTreeMap<&str, &Value> {
    let pairs = map(value).expect("typed map");
    let entries: BTreeMap<_, _> = pairs.iter().map(|pair| {
        (pair[0].as_str().expect("map key"), &pair[1])
    }).collect();
    assert_eq!(entries.len(), pairs.len(), "duplicate typed-map keys");
    entries
}

fn accounts(value: &Value) -> BTreeMap<&str, &Value> {
    let rows = tagged(value, "array").expect("ledger account array");
    let accounts: BTreeMap<_, _> = rows.iter().map(|row| {
        let id = field(map(row).unwrap(), "account_id").unwrap().as_str().unwrap();
        (id, row)
    }).collect();
    assert_eq!(accounts.len(), rows.len(), "duplicate ledger accounts");
    accounts
}

fn assert_legacy_state_is_preserved(before: &Value, after: &Value, world: &InitialWorld) {
    let old_macro = entries(&before["markets"]);
    let new_macro = entries(&after["markets"]);
    let old_markets = entries(old_macro["market_states"]);
    let new_markets = entries(new_macro["market_states"]);
    assert_eq!(old_markets.len(), 50, "fixture must be the historical 50-market world");
    assert_eq!(new_markets.len(), 61);
    assert_eq!(integer(new_macro["catalog_version"]).unwrap(), 2);
    assert_eq!(tagged(old_macro["shipments"], "array").unwrap().len(), 96);
    for (key, value) in &old_macro {
        if *key != "market_states" {
            assert!(new_macro.get(key) == Some(value), "saved market field changed: {key}");
        }
    }
    for (id, row) in &old_markets {
        assert!(new_markets.get(id) == Some(row), "saved market changed: {id}");
    }
    let added_market_ids: BTreeSet<_> = new_markets.keys()
        .filter(|id| !old_markets.contains_key(**id)).copied().collect();
    let expected_market_ids: BTreeSet<_> = ADDED_UNITS.iter()
        .map(|unit| format!("market:legacy_aggregate:{unit}")).collect();
    assert_eq!(added_market_ids, expected_market_ids.iter().map(String::as_str).collect());
    let goods: BTreeSet<_> = entries(entries(old_markets.values().next().unwrap())["inventory"])
        .keys().copied().collect();
    for unit in ADDED_UNITS {
        let id = format!("market:legacy_aggregate:{unit}");
        let row = entries(new_markets[id.as_str()]);
        assert_eq!(row["market_id"].as_str(), Some(id.as_str()));
        assert_eq!(row["source_economic_aggregate_id"].as_str(), Some(unit));
        assert_eq!(integer(row["last_settlement_hour"]).unwrap(), 24);
        assert_eq!(integer(row["trade_balance_centimes"]).unwrap(), 0);
        assert_eq!(integer(row["tariff_revenue_centimes"]).unwrap(), 0);
        assert!(number(row["gold_reserve_units"]).unwrap() >= 0.0);
        assert!(entries(row["daily_totals"]).is_empty(), "new market has invented daily totals: {unit}");
        let inventory = entries(row["inventory"]);
        let prices = entries(row["prices"]);
        let metrics = entries(row["daily_metrics"]);
        for values in [&inventory, &prices, &metrics] {
            assert_eq!(values.keys().copied().collect::<BTreeSet<_>>(), goods);
        }
        for good in &goods {
            assert!(number(inventory[good]).unwrap() >= 0.0, "invalid new inventory: {unit}/{good}");
            assert!((0..=i64::from(i32::MAX)).contains(&integer(prices[good]).unwrap()));
            for (metric, amount) in entries(metrics[good]) {
                assert_eq!(number(amount).unwrap(), 0.0, "invented past activity: {unit}/{good}/{metric}");
            }
        }
    }

    let old_ledger = entries(&before["ledger"]);
    let new_ledger = entries(&after["ledger"]);
    let old_accounts = accounts(old_ledger["accounts"]);
    let new_accounts = accounts(new_ledger["accounts"]);
    assert_eq!(old_accounts.len(), 129);
    assert_eq!(tagged(old_ledger["transactions"], "array").unwrap().len(), 319);
    for (key, value) in &old_ledger {
        if *key != "accounts" {
            assert!(new_ledger.get(key) == Some(value), "saved ledger field changed: {key}");
        }
    }
    for (id, row) in &old_accounts {
        assert!(new_accounts.get(id) == Some(row), "saved ledger account changed: {id}");
    }
    let added_accounts: BTreeSet<_> = new_accounts.keys()
        .filter(|id| !old_accounts.contains_key(**id)).copied().collect();
    let expected_accounts: BTreeSet<_> = ADDED_FIRMS.iter().map(|firm| format!("account:{firm}"))
        .chain(ADDED_UNITS.iter().map(|unit| {
            format!("account:market_receipts:market:legacy_aggregate:{unit}")
        })).collect();
    assert_eq!(expected_accounts.len(), 69);
    assert_eq!(added_accounts, expected_accounts.iter().map(String::as_str).collect());
    for firm in ADDED_FIRMS {
        let owner = format!("firm:{firm}");
        let account = world.ledger.default_account(&owner).expect("added processing firm account");
        assert_eq!(account.account_id, format!("account:{firm}"));
        assert_eq!((account.cash, account.reserved, account.available), (0, 0, 0),
            "migration minted cash for {owner}");
    }
    for unit in ADDED_UNITS {
        let owner = format!("market:legacy_aggregate:{unit}");
        let account = world.ledger.default_account(&owner).expect("added market receipts account");
        assert_eq!(account.account_id, format!("account:market_receipts:{owner}"));
        assert_eq!((account.cash, account.reserved, account.available), (0, 0, 0),
            "migration minted cash for {owner}");
    }

    let old_local = before["local_markets"].as_object().unwrap();
    let new_local = after["local_markets"].as_object().unwrap();
    assert_eq!(old_local.len(), 112);
    for (id, row) in old_local {
        assert!(new_local.get(id) == Some(row), "saved local market changed: {id}");
    }
    let added_local_units: BTreeSet<_> = new_local.iter()
        .filter(|(id, _)| !old_local.contains_key(*id))
        .map(|(_, row)| row["unit"].as_str().unwrap()).collect();
    assert_eq!(added_local_units, ADDED_UNITS.into_iter().collect());
    // Post-fixture systems extend these records with defaults. Require the old
    // fields to match exactly, together with the complete expected additions.
    let mut armies = before["armies"].clone();
    armies["war"] = serde_json::json!({"countries": {}, "districts": {}, "last_day": null});
    armies["depots"] = serde_json::json!({});
    let mut enterprises = before["enterprises"].clone();
    enterprises["workshops"] = serde_json::json!({});
    enterprises["equity"] = serde_json::json!({});
    let mut finance = before["finance"].clone();
    finance["private_credit"] = serde_json::to_value(
        crate::formal_bootstrap::finance::private_credit::PrivateCredit::default(),
    ).unwrap();
    let upgraded = BTreeMap::from([("armies", armies), ("enterprises", enterprises), ("finance", finance)]);
    for (key, value) in before.as_object().unwrap() {
        if key == "character" {
            // This fixture has no player prologue. Its v1 character records
            // carry no literacy and must keep all other named-person state.
            let mut expected: Value = serde_json::from_str(value.as_str().unwrap()).unwrap();
            assert_eq!(expected["schema"], "formal_character_state_v1");
            expected["schema"] = Value::String("formal_character_state_v2".into());
            let literacy = serde_json::to_value(wwo_character_core::Literacy::default()).unwrap();
            for person in expected["people"].as_object_mut().unwrap().values_mut() {
                assert!(person.get("player").is_none() && person.get("literacy").is_none());
                person["literacy"] = literacy.clone();
            }
            let restored: Value = serde_json::from_str(after[key].as_str().unwrap()).unwrap();
            assert!(restored == expected, "saved character state changed beyond literacy migration");
        } else if !["markets", "ledger", "local_markets"].contains(&key.as_str()) {
            let expected = upgraded.get(key.as_str()).unwrap_or(value);
            assert!(after.get(key) == Some(expected), "saved world field changed: {key}");
        }
    }
}

#[test]
fn a85d2404_native_markets_preserve_history_and_resume() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&root).expect("load current formal inputs");
    let (bytes, before) = fixture();
    assert_eq!(before["population"]["opening_version"], 44);
    let slot = TestSlot::new();
    std::fs::write(&slot.0, &bytes).expect("write fixed historical slot");
    let world = read_native_slot(&slot.0, &bootstrap)
        .expect("restore the actual a85d2404 50-market native slot");
    assert_eq!(world.clock().snapshot().total_minutes, 1440);
    assert_eq!(world.macro_economy().markets().len(), 61);
    let migrated = world.snapshot();
    assert_legacy_state_is_preserved(&before, &migrated, &world);
    write_native_slot(&slot.0, &world).expect("write migrated native slot");
    let mut restored = read_native_slot(&slot.0, &bootstrap).expect("read migrated native slot");
    assert!(restored.snapshot() == migrated, "migrated save changed on second native restore");
    restored.advance_migrated_domains(1440, &BTreeMap::new()).expect("advance migrated world one day");
    assert_eq!(restored.clock().snapshot().total_minutes, 2880);
    assert_eq!(restored.macro_economy().markets().len(), 61);
    let advanced = restored.snapshot();
    write_native_slot(&slot.0, &restored).expect("write advanced migrated slot");
    let reloaded = read_native_slot(&slot.0, &bootstrap).expect("read advanced migrated slot");
    assert!(reloaded.snapshot() == advanced, "continued world changed on native restore");
}

#[test]
fn a85d2404_native_market_migration_rejects_corrupt_rosters() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&root).expect("load current formal inputs");
    let (bytes, before) = fixture();
    let header_end = bytes.iter().position(|&byte| byte == b'\n').unwrap();
    let slot = TestSlot::new();
    for case in ["missing", "duplicate", "unknown", "wrong_hour", "current_catalog_with_legacy_roster"] {
        let mut malformed = before.clone();
        let fields = malformed["markets"][1].as_array_mut().unwrap();
        if case == "current_catalog_with_legacy_roster" {
            // A v2 slot with all eleven additions removed must not be mistaken
            // for a migratable v1 slot, even when the other fifty IDs are exact.
            fields.push(serde_json::json!(["catalog_version", crate::formal_save::typed_int(2)]));
        }
        let rows = fields.iter_mut().find(|pair| pair[0] == "market_states")
            .unwrap()[1][1].as_array_mut().unwrap();
        match case {
            "missing" => { rows.pop(); }
            "duplicate" => { rows[0] = rows[1].clone(); }
            "unknown" => {
                rows[0][0] = serde_json::json!("market:legacy_aggregate:unknown_1900");
                let row = rows[0][1][1].as_array_mut().unwrap();
                for pair in row {
                    if pair[0] == "market_id" { pair[1] = serde_json::json!("market:legacy_aggregate:unknown_1900"); }
                    if pair[0] == "source_economic_aggregate_id" { pair[1] = serde_json::json!("unknown_1900"); }
                }
            }
            "wrong_hour" => {
                let row = rows[0][1][1].as_array_mut().unwrap();
                row.iter_mut().find(|pair| pair[0] == "last_settlement_hour")
                    .unwrap()[1] = crate::formal_save::typed_int(0);
            }
            "current_catalog_with_legacy_roster" => {}
            _ => unreachable!(),
        }
        let mut corrupted = bytes[..=header_end].to_vec();
        serde_json::to_writer(&mut corrupted, &malformed).unwrap();
        std::fs::write(&slot.0, corrupted).unwrap();
        let result = read_native_slot(&slot.0, &bootstrap);
        assert!(result.is_err(), "accepted {case} historical market roster");
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn a85d2404_native_market_migration_rejects_duplicate_catalog_fields() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&root).expect("load current formal inputs");
    let (bytes, before) = fixture();
    let header_end = bytes.iter().position(|&byte| byte == b'\n').unwrap();
    let slot = TestSlot::new();
    for key in ["catalog_version", "market_states"] {
        let mut malformed = before.clone();
        let fields = malformed["markets"][1].as_array_mut().unwrap();
        if key == "catalog_version" {
            // Looking up only the first version would silently treat this
            // contradictory v1/v2 payload as a migratable historical catalogue.
            fields.push(serde_json::json!([key, crate::formal_save::typed_int(1)]));
            fields.push(serde_json::json!([key, crate::formal_save::typed_int(2)]));
        } else {
            let duplicate = fields.iter().find(|pair| pair[0] == key).unwrap().clone();
            fields.push(duplicate);
        }
        let mut corrupted = bytes[..=header_end].to_vec();
        serde_json::to_writer(&mut corrupted, &malformed).unwrap();
        std::fs::write(&slot.0, corrupted).unwrap();
        let result = read_native_slot(&slot.0, &bootstrap);
        assert!(result.is_err(), "accepted duplicate {key} in the historical market catalogue");
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    }
}
