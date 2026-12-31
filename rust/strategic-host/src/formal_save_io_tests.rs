use super::*;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const SMALL_LIMITS: NativeLimits = NativeLimits { encoded: 64 * 1024, decoded: 64 * 1024 };
static SLOT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TestSlot(PathBuf);

impl TestSlot {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("wwo-native-io-{}-{}.json",
            std::process::id(), SLOT_SEQUENCE.fetch_add(1, Ordering::Relaxed))))
    }
}

impl Drop for TestSlot {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_extension("json.rust-tmp"));
    }
}

fn summary() -> NativeSlotSummary {
    NativeSlotSummary {
        opening: "country_fra".to_owned(),
        clock: GameClock::default().snapshot(),
        written_access: Some(false),
        economic_opening: EconomicOpening::Legacy,
    }
}

fn container(format: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&(format, summary())).unwrap();
    bytes.push(b'\n');
    bytes.extend_from_slice(body);
    bytes
}

fn frame(body: &[u8]) -> Vec<u8> {
    let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
    encoder.window_log(NATIVE_WINDOW_LOG).unwrap();
    encoder.include_checksum(true).unwrap();
    encoder.write_all(body).unwrap();
    encoder.finish().unwrap()
}

fn read_bytes(bytes: &[u8], limits: NativeLimits) -> io::Result<Value> {
    let mut reader = Cursor::new(bytes);
    let (encoding, summary, header_bytes) = read_native_header(&mut reader)?;
    summary.validate()?;
    read_native_body(reader, encoding, header_bytes, limits)
}

#[test]
fn r6_service_opening_versions_keep_native_delta_stock() -> io::Result<()> {
    use crate::formal_bootstrap::MarketLayout;
    use crate::military_grid::GridTopology;
    let bootstrap = WorldBootstrap::load()?;
    // Explicit old anchor, not a new world with the tag merely removed.
    for revision in [EconomicOpening::BatchX, EconomicOpening::LocalServiceStockV2, EconomicOpening::IndustrialAdmissionV3] {
        let world = bootstrap.native_opening_for_slot_with_topology("country_fra", None, None, false,
            MarketLayout::Wave1, revision, GridTopology::EdgeV2)?;
        let quantity = world.macro_economy().markets()["country_fra"].commodities["freight_service"].inventory;
        if revision == EconomicOpening::BatchX { assert!(quantity > 0.); } else { assert_eq!(quantity, 0.); }
        let reconstructed = bootstrap.native_opening_for_slot_with_topology("country_fra", None, None, false,
            MarketLayout::Wave1, revision, GridTopology::EdgeV2)?;
        assert!(world.native_opening == reconstructed.native_opening, "neutral opening is not deterministic");
    }
    let world = bootstrap.create("country_fra")?;
    assert_eq!(world.macro_economy().markets()["country_fra"].commodities["freight_service"].inventory, 0.);
    let slot = TestSlot::new();
    write_native_slot(&slot.0, &world)?;
    let resumed = read_native_slot(&slot.0, &bootstrap)?;
    assert_eq!(resumed.macro_economy().markets()["country_fra"].commodities["freight_service"].inventory, 0.);
    assert_eq!(resumed.snapshot(), world.snapshot());
    Ok(())
}

#[test]
fn mineral_lifecycle_native_day_45_replays_to_day_90() -> io::Result<()> {
    use crate::formal_clock::MINUTES_PER_DAY;
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("british_isles_1900")?;
    let advance = |world: &mut InitialWorld, end| -> io::Result<()> {
        world.advance_migrated_domains(45 * MINUTES_PER_DAY, &BTreeMap::new())?;
        assert_eq!(world.clock().current_day(), end);
        Ok(())
    };
    let slot = TestSlot::new();
    let save = |world: &InitialWorld| -> io::Result<Vec<u8>> {
        write_native_slot(&slot.0, world)?;
        fs::read(&slot.0)
    };
    advance(&mut world, 45)?;
    let book = world.minerals();
    assert!(book.iter().any(|(_, good, mine)| good == "coal" && mine.extracted_milli() > 0));
    assert!(book.specie().iter().all(|&v| v > 0), "mined specie {:?}", book.specie());
    let bytes = save(&world)?;
    let mut resumed = read_native_slot(&slot.0, &bootstrap)?;
    assert!(bytes == save(&resumed)?, "native mineral checkpoint changed at D45");
    let (continuous, reloaded) = rayon::join(|| advance(&mut world, 90), || advance(&mut resumed, 90));
    continuous?;
    reloaded?;
    assert!(save(&world)? == save(&resumed)?, "native continuation differs at D90");
    Ok(())
}

#[test]
fn native_encodings_preserve_json_and_binary_writes_are_deterministic() {
    let slot = TestSlot::new();
    let snapshot = json!({
        "history": "saved history 历史".repeat(1024),
        "nested": [null, true, {"signed": i64::MIN, "unsigned": u64::MAX, "float": 0.1}],
    });
    let legacy = container(NATIVE_FORMAT, &serde_json::to_vec(&snapshot).unwrap());
    // Old JSON is governed by its decoded limit, even if larger than the
    // compressed-file budget (as with the existing 198 MiB year-end save).
    assert_eq!(read_bytes(&legacy, NativeLimits { encoded: 1, ..SMALL_LIMITS }).unwrap(), snapshot);
    write_native_container(&slot.0, &summary(), &snapshot, SMALL_LIMITS).unwrap();
    let binary = fs::read(&slot.0).unwrap();
    assert_eq!(read_bytes(&binary, SMALL_LIMITS).unwrap(), snapshot);
    assert_eq!(native_slot_summary_with_format(&slot.0).unwrap().1, NATIVE_BINARY_FORMAT);
    assert!(binary.windows(5).any(|w| w == b"WWOB\x02"));
    let listed = native_slot_summary(&slot.0).unwrap();
    assert_eq!(listed.opening, summary().opening);
    assert_eq!(listed.clock, summary().clock);
    assert_eq!(listed.written_access, Some(false));

    write_native_container(&slot.0, &summary(), &snapshot, SMALL_LIMITS).unwrap();
    assert_eq!(fs::read(&slot.0).unwrap(), binary);
}

#[test]
fn native_json_limit_requires_real_eof_for_both_encodings() {
    let body = br#"{"value":[1,2,3]}"#;
    let limits = NativeLimits { decoded: body.len() as u64, ..SMALL_LIMITS };
    let mut oversized = body.to_vec();
    oversized.push(b' '); // Valid JSON whitespace must not disappear at the limit.
    for format in [NATIVE_FORMAT, NATIVE_ZSTD_FORMAT] {
        let encode = |bytes: &[u8]| {
            container(format, &if format == NATIVE_FORMAT { bytes.to_vec() } else { frame(bytes) })
        };
        assert_eq!(read_bytes(&encode(body), limits).unwrap(), json!({"value": [1, 2, 3]}));
        let error = read_bytes(&encode(&oversized), limits).unwrap_err();
        assert!(error.to_string().contains("native save JSON is too large"), "{format}: {error}");
        let error = read_bytes(&encode(body), NativeLimits { decoded: limits.decoded - 1, ..limits }).unwrap_err();
        assert!(error.to_string().contains("native save JSON is too large"), "{format}: {error}");
    }
}

#[test]
fn native_compressed_limit_includes_header_and_complete_frame() {
    let snapshot = json!({"value": "bounded"});
    let bytes = container(NATIVE_ZSTD_FORMAT, &frame(&serde_json::to_vec(&snapshot).unwrap()));
    let limits = NativeLimits { encoded: bytes.len() as u64, ..SMALL_LIMITS };
    assert_eq!(read_bytes(&bytes, limits).unwrap(), snapshot);
    let error = read_bytes(&bytes, NativeLimits { encoded: limits.encoded - 1, ..limits }).unwrap_err();
    assert!(error.to_string().contains("compressed native save is too large"), "{error}");
    let header_bytes = bytes.iter().position(|&byte| byte == b'\n').unwrap() as u64 + 1;
    let error = read_bytes(&bytes, NativeLimits { encoded: header_bytes - 1, ..limits }).unwrap_err();
    assert!(error.to_string().contains("compressed native save is too large"), "{error}");
}

#[test]
fn native_frame_rejects_truncation_corruption_and_trailing_data() {
    let bytes = container(NATIVE_ZSTD_FORMAT, &frame(br#"{"value":1}"#));
    let header_bytes = bytes.iter().position(|&byte| byte == b'\n').unwrap() + 1;
    // The JSON may already be complete when only the frame checksum is missing.
    for length in [header_bytes, header_bytes + 1, bytes.len() - 4, bytes.len() - 1] {
        assert!(read_bytes(&bytes[..length], SMALL_LIMITS).is_err(), "accepted truncation at {length}");
    }
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(read_bytes(&corrupt, SMALL_LIMITS).is_err(), "accepted corrupt checksum");
    for suffix in [b" ".to_vec(), frame(b""), frame(b" ")] {
        let mut appended = bytes.clone();
        appended.extend_from_slice(&suffix);
        let error = read_bytes(&appended, SMALL_LIMITS).unwrap_err();
        assert!(error.to_string().contains("trailing data after native save frame"), "{error}");
    }
    assert!(read_bytes(&container(NATIVE_ZSTD_FORMAT, &frame(b"{} null")), SMALL_LIMITS).is_err());
    assert!(read_bytes(&container(NATIVE_ZSTD_FORMAT, b"{}"), SMALL_LIMITS).is_err());
    assert!(read_bytes(&container(NATIVE_FORMAT, &frame(b"{}")), SMALL_LIMITS).is_err());
}

#[test]
fn native_write_limits_preserve_existing_slot_and_remove_temporary_file() {
    let slot = TestSlot::new();
    let snapshot = json!({"value": "saved before the failed write"});
    write_native_container(&slot.0, &summary(), &snapshot, SMALL_LIMITS).unwrap();
    let original = fs::read(&slot.0).unwrap();
    let exact = NativeLimits {
        encoded: original.len() as u64,
        decoded: binary::encode(&snapshot).unwrap().len() as u64,
    };
    {
        let limits = NativeLimits { decoded: exact.decoded - 1, ..exact };
        let message = "binary native save is too large";
        let error = write_native_container(&slot.0, &summary(), &snapshot, limits).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert_eq!(fs::read(&slot.0).unwrap(), original);
        assert!(!slot.0.with_extension("json.rust-tmp").exists());
    }
    write_native_container(&slot.0, &summary(), &snapshot, exact).unwrap();
    assert_eq!(fs::read(&slot.0).unwrap(), original);
    assert_eq!(read_bytes(&original, exact).unwrap(), snapshot);
}

#[test]
fn binary_layouts_and_malformed_input() {
    let row = json!({"repeated_field_name": ["map", [["id", ["int", "-52"]], ["active", true]]], "v": -0.0});
    let value = Value::Array(vec![row; 1000]);
    let bytes = binary::encode(&value).unwrap();
    assert_eq!(bytes.windows(19).filter(|w| *w == b"repeated_field_name").count(), 1);
    let loaded = binary::decode(&bytes, SMALL_LIMITS.decoded).unwrap();
    assert_eq!(serde_json::to_vec(&loaded).unwrap(), serde_json::to_vec(&value).unwrap());
    assert!(binary::decode(&bytes, 10).is_err());
    assert!(binary::decode(&bytes[..bytes.len()-1], SMALL_LIMITS.decoded).is_err());
    for tail in [&[0, 0][..], &[6, 1], &[8, 2], &[7, 255, 0], &[7, 255], &[6, 0, 1, 255]] {
        assert!(binary::decode(&[b"WWOB\x02", tail].concat(), SMALL_LIMITS.decoded).is_err());
    }
}

#[test]
fn binary_sparse_rows_preserve_prices_counts_and_global_symbols() {
    let mut ages = vec![0u64;126];
    ages[0] = 19;
    ages[125] = u64::MAX;
    let row = json!({
        "series": [[1, [124, 156.199537, 5.617, null]], [29,[126, 111.0, 0.00000003, [132,112.0,109.0,110.0]]],
            [54, [835, 0.00000011, 0.012345678, [837, 5291.08707, 0.00000002, 14.123456]]]],
        "post": {"minute": 1440, "change": {"kind":"anonymous_deaths","unit":"center_45","cohort":0,"members":1}},
        "legs": [["sea:003",true],["rail:local",false]],
        "account": "account:market_receipts:market:legacy_aggregate:center_45",
        "route": "sea:003", "market:legacy_aggregate:center_45": [false, null],
        "age_totals": ages, "counts": [12,0,0], "other": [0,0,0],
        "batch": ["organization_fund:abc:0", "organization_fund:abc:1"]
    });
    let data = Value::Array(vec![row; 12]);
    let bytes = binary::encode(&data).unwrap();
    assert_eq!(bytes.windows(9).filter(|s| *s == b"center_45").count(), 1);
    let read = binary::decode(&bytes, SMALL_LIMITS.decoded).unwrap();
    assert_eq!(serde_json::to_vec(&read).unwrap(), serde_json::to_vec(&data).unwrap());
    assert_eq!(binary::encode(&read).unwrap(), bytes);
}

#[test]
fn native_slot_listing_accepts_all_headers_without_reading_world() {
    let slot = TestSlot::new();
    let mut old_summary = summary();
    old_summary.written_access = None;
    for format in [NATIVE_BINARY_FORMAT, NATIVE_FORMAT, NATIVE_ZSTD_FORMAT] {
        let mut bytes = if format == NATIVE_BINARY_FORMAT { b"WWOB\x02".to_vec() } else { Vec::new() };
        serde_json::to_writer(&mut bytes, &(format, &old_summary)).unwrap();
        bytes.extend_from_slice(b"\nbody is deliberately absent or invalid");
        fs::write(&slot.0, &bytes).unwrap();
        let listed = native_slot_summary(&slot.0).unwrap();
        assert_eq!(listed.opening, old_summary.opening);
        assert_eq!(listed.clock, old_summary.clock);
        assert_eq!(listed.written_access, None);
    }
}

#[test]
fn native_headers_remain_bounded_and_validated() {
    let slot = TestSlot::new();
    let mut header = container(NATIVE_ZSTD_FORMAT, b"");
    header.pop();
    header.resize(NATIVE_HEADER_BYTES as usize - 1, b' ');
    header.push(b'\n');
    fs::write(&slot.0, &header).unwrap();
    assert!(native_slot_summary(&slot.0).is_ok());
    header.insert(0, b' ');
    fs::write(&slot.0, &header).unwrap();
    assert!(native_slot_summary(&slot.0).is_err());
    fs::write(&slot.0, container("unknown_native_format", b"")).unwrap();
    assert!(native_slot_summary(&slot.0).is_err());
    let mut invalid_clock = summary();
    invalid_clock.clock.total_minutes = -1;
    let mut bytes = serde_json::to_vec(&(NATIVE_ZSTD_FORMAT, invalid_clock)).unwrap();
    bytes.push(b'\n');
    fs::write(&slot.0, &bytes).unwrap();
    assert!(native_slot_summary(&slot.0).is_err());
}
