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


// This fixed slot records paid, still-active consignments with explicit frozen
// destination stock accounts. Derive the expected basis from those original
// invoices only, never from the restored cost book or today's routing helpers.
fn legacy_paid_transit_costs(before: &Value) -> BTreeMap<&str, i64> {
    let macro_fields = entries(&before["markets"]);
    let shipments = tagged(macro_fields["shipments"], "array").unwrap();
    let local = before["local_markets"].as_object().unwrap();
    let mut costs = BTreeMap::<&str, i64>::new();
    assert_eq!(shipments.len(), 96);
    for saved in shipments {
        let shipment = entries(saved);
        assert_eq!(shipment["status"].as_str(), Some("in_transit"));
        assert_eq!(integer(shipment["dispatch_hour"]).unwrap(), 24);
        let carriage = entries(shipment["carriage"]);
        let stock_accounts = entries(carriage["stock_markets"]);
        let receiving = stock_accounts["destination"].as_str().unwrap();
        let destination = shipment["destination_entity_id"].as_str().unwrap();
        let node = local.get(receiving).expect("saved consignment's destination account");
        assert_eq!(node["unit"].as_str(), Some(destination));
        let value = integer(shipment["value_centimes"]).unwrap();
        assert!(value > 0, "the fixed consignment must have a paid goods invoice");
        let total = costs.entry(receiving).or_default();
        *total = total.checked_add(value).expect("saved destination invoices overflow");
    }
    assert_eq!(costs.len(), 20, "fixed historical receiving-account count");
    assert_eq!(costs.values().sum::<i64>(), 396_579, "fixed paid goods value in transit");
    costs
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
    let transit = legacy_paid_transit_costs(before);
    for (id, row) in old_local {
        // a85d predates both cost disclosures. Its cash, stock, population and
        // every other saved field must remain byte-value equivalent; the only
        // additions are the empty cost book and evidenced paid goods in transit.
        assert!(row.get("production_costs").is_none());
        assert!(row.get("unrecovered_production_cost").is_none());
        let mut expected = row.clone();
        let paid = transit.get(id.as_str()).copied().unwrap_or(0);
        expected["production_costs"] = if paid == 0 {
            serde_json::json!({})
        } else {
            serde_json::json!({"in_transit": paid as f64})
        };
        if paid > 0 {
            expected["unrecovered_production_cost"] = serde_json::json!(paid as f64);
        }
        // Whole-row equality also rejects any invented stock/receivable cost,
        // extra cost-book field, new cash, or an unrelated migration change.
        assert!(new_local.get(id) == Some(&expected), "saved local market changed: {id}");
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
    let mut world = read_native_slot(&slot.0, &bootstrap)
        .expect("restore the actual a85d2404 50-market native slot");
    assert_eq!(world.clock().snapshot().total_minutes, 1440);
    assert_eq!(world.macro_economy().markets().len(), 61);
    let migrated = world.snapshot();
    assert_legacy_state_is_preserved(&before, &migrated, &world);
    // Saint-Denis is now a real stop on the existing Paris-Lille service, but
    // this source-version-44 slot accounted for its residents in the domestic
    // pool. Routing admission must not mint another till, stock or population.
    let check_scope = |world: &InitialWorld| {
        const CENTER: &str = "market:center:place:saint_denis";
        const POOL: &str = "administrative_region:france_arrondissement_752";
        let network = world.transport.network();
        assert!(network.admitted_rail_stops().any(|stop| stop == "place:saint_denis"));
        assert_eq!(network.node("place:saint_denis").unwrap().kind, crate::transport::NodeKind::City);
        assert!(!world.macro_economy.local.contains_key(CENTER));
        let book = world.administrative_market_book().unwrap();
        assert_eq!(book.pool_markets[POOL], world.macro_economy.markets()["country_fra"].id);
        assert_eq!(book.nodes.values().filter(|node| node.unit == "country_fra")
            .map(|node| node.population.residents).sum::<u64>(),
            world.population.totals()["country_fra"]);
    };
    check_scope(&world);
    world.administrative_market_book = None;
    world.refresh_administrative_markets();
    check_scope(&world);
    assert!(world.snapshot() == migrated, "rebuilding market access changed saved accounts");
    write_native_slot(&slot.0, &world).expect("write migrated native slot");
    let mut restored = read_native_slot(&slot.0, &bootstrap).expect("read migrated native slot");
    assert!(restored.snapshot() == migrated, "migrated save changed on second native restore");
    check_scope(&restored);
    restored.advance_migrated_domains(1440, &BTreeMap::new()).expect("advance migrated world one day");
    check_scope(&restored);
    assert_eq!(restored.clock().snapshot().total_minutes, 2880);
    assert_eq!(restored.macro_economy().markets().len(), 61);
    let advanced = restored.snapshot();
    write_native_slot(&slot.0, &restored).expect("write advanced migrated slot");
    let reloaded = read_native_slot(&slot.0, &bootstrap).expect("read advanced migrated slot");
    assert!(reloaded.snapshot() == advanced, "continued world changed on native restore");
    check_scope(&reloaded);
}

#[test]
fn a85d2404_market_catchments_reject_other_missing_or_unknown_accounts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&root).unwrap();
    let (_, before) = fixture();
    for unknown in [false, true] {
        let mut malformed = before.clone();
        let nodes = malformed["local_markets"].as_object_mut().unwrap();
        let paris = nodes.remove("market:center:place:paris").unwrap();
        if unknown {
            nodes.insert("market:center:place:unknown_legacy_stop".into(), paris);
        }
        let error = match bootstrap.restore_native(serde_json::from_value(malformed).unwrap()) {
            Ok(_) => panic!("accepted an unknown or missing ordinary market catchment"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("saved market catchments differ"));
    }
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
