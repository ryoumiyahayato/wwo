use std::{collections::BTreeMap, fs, path::Path};
use serde_json::Value;

fn read_json(path: &Path) -> Value {
    println!("cargo:rerun-if-changed={}", path.display());
    serde_json::from_slice(&fs::read(path).unwrap()).expect("invalid geographic catalogue")
}

fn build_place_names(output: &Path) {
    let root = Path::new("../../data/world_map");
    let mut names = BTreeMap::<String,String>::new();
    for (file, collection, field, prefix) in [
        ("world_admin1", "regions", "name_zh", "modern_admin1_fallback:"),
        ("historical/global_admin2_1900", "regions", "name", ""),
        ("historical/france_administrative_identity_1900", "units", "name_zh", ""),
        ("historical/france_lower_1900_identity", "units", "name_zh", ""),
        ("historical/britain_historic_counties_identity", "units", "name_zh", ""),
        ("historical/german_administration_1900_identity", "units", "name_zh", ""),
        ("historical/russian_empire_1897_identity", "units", "name_zh", ""),
        ("ports", "ports", "name", "place:"), ("cities", "cities", "name", "place:"),
        ("road_segments", "segments", "name", ""), ("rail_segments", "segments", "name", ""),
        ("shipping_routes", "routes", "name", ""),
    ] {
        let data = read_json(&root.join(format!("{file}.json")));
        for row in data[collection].as_array().expect("invalid place collection") {
            let id = row["id"].as_str().unwrap();
            if let Some(name) = row[field].as_str().filter(|s| s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))) {
                names.insert(format!("{prefix}{id}"), name.into());
                if let Some(key) = row["transport_node_id"].as_str() {
                    names.insert(key.into(), name.into());
                }
            }
        }
    }
    let opening = read_json(Path::new("../../data/character/prologue/place-names-zh.json"));
    for (id, value) in opening.as_object().unwrap() {
        names.entry(id.clone()).or_insert_with(|| value.as_str().unwrap().into());
    }
    fs::write(output.join("place-names-zh.json"), serde_json::to_vec(&names).unwrap()).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_SOURCE");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_ALLOCATION");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    build_place_names(&output);
    let flags = std::path::Path::new("../../assets/historical_flags/1900").canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", flags.display());
    let mut files: Vec<_> = std::fs::read_dir(flags).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png")).collect();
    files.sort();
    let mut index = String::from("&[");
    for path in files {
        let key = path.file_stem().unwrap().to_str().unwrap();
        index.push_str(&format!("({key:?}, include_bytes!({path:?})),\n"));
    }
    index.push(']');
    std::fs::write(output.join("historical_flags.rs"), index).unwrap();
    let source = std::env::var("WWO_BUILD_SOURCE").unwrap_or_else(|_| "unknown|unknown".into());
    std::fs::write(output.join("wwo-build-id.txt"), format!("0|{source}")).unwrap();
}
