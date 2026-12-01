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
fn native_encodings_preserve_json_and_compressed_writes_are_deterministic() {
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
    let compressed = fs::read(&slot.0).unwrap();
    let header_end = compressed.iter().position(|&byte| byte == b'\n').unwrap();
    let (format, _): (String, NativeSlotSummary) = serde_json::from_slice(&compressed[..header_end]).unwrap();
    assert_eq!(format, NATIVE_ZSTD_FORMAT);
    assert!(compressed.len() < legacy.len());
    assert_eq!(read_bytes(&compressed, SMALL_LIMITS).unwrap(), snapshot);
    let listed = native_slot_summary(&slot.0).unwrap();
    assert_eq!(listed.opening, summary().opening);
    assert_eq!(listed.clock, summary().clock);
    assert_eq!(listed.written_access, Some(false));

    write_native_container(&slot.0, &summary(), &snapshot, SMALL_LIMITS).unwrap();
    assert_eq!(fs::read(&slot.0).unwrap(), compressed);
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
    let slot = TestSlot::new();
    let snapshot = json!({"value": "bounded"});
    write_native_container(&slot.0, &summary(), &snapshot, SMALL_LIMITS).unwrap();
    let bytes = fs::read(&slot.0).unwrap();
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
    let slot = TestSlot::new();
    write_native_container(&slot.0, &summary(), &json!({"value": 1}), SMALL_LIMITS).unwrap();
    let bytes = fs::read(&slot.0).unwrap();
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
        decoded: serde_json::to_vec(&snapshot).unwrap().len() as u64,
    };
    for (limits, message) in [
        (NativeLimits { encoded: exact.encoded - 1, ..exact }, "compressed native save is too large"),
        (NativeLimits { decoded: exact.decoded - 1, ..exact }, "native save JSON is too large"),
    ] {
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
fn native_slot_listing_accepts_both_headers_without_reading_world() {
    let slot = TestSlot::new();
    let mut old_summary = summary();
    old_summary.written_access = None;
    for format in [NATIVE_FORMAT, NATIVE_ZSTD_FORMAT] {
        let mut bytes = serde_json::to_vec(&(format, &old_summary)).unwrap();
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
