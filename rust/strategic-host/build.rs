fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_SOURCE");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_ALLOCATION");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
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
