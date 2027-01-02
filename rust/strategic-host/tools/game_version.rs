//! One player-facing label for the Rust UI, diagnostics and Windows properties.
use std::{env, fs, path::{Path, PathBuf}, process::Command};

pub fn emit(out: &Path) {
    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap().parse::<u16>().unwrap();
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap().parse::<u16>().unwrap();
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap().parse::<u16>().unwrap();
    let source = env::var("WWO_BUILD_SOURCE").unwrap_or_else(|_| "unknown|unknown".into());
    let channel = env::var("WWO_BUILD_ALLOCATION").unwrap_or_else(|_| "development".into());
    let mut number = 0u16;
    let suffix = match channel.as_str() {
        "release" => {
            assert_eq!(env::var("PROFILE").as_deref(), Ok("release"));
            assert_eq!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows"));
            assert_eq!(env::var("CARGO_CFG_TARGET_ENV").as_deref(), Ok("msvc"));
            assert!(source.ends_with("|clean"), "Official releases require clean source");
            number = env::var("WWO_RELEASE_NUMBER").expect("Missing release number")
                .parse().expect("Release number must fit Windows VERSIONINFO");
            assert!(number > 0);
            format!("Build {number:03}")
        }
        "local" => "Preview".into(),
        "validation" => "Validation".into(),
        "development" => "Development".into(),
        _ => panic!("Unknown WWO build channel"),
    };
    let label = format!("WWO 1900 — {major}.{minor} · {suffix}");
    println!("cargo:rustc-env=WWO_DISPLAY_VERSION={label}");
    let identity = format!("{number}|{source}|{channel}");
    fs::write(out.join("wwo-build-id.txt"), identity).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        windows_properties(out, &label, [major, minor, patch, number]);
    }
}

// A standard Windows SDK resource, linked only into the desktop game.
fn windows_properties(out: &Path, label: &str, [major, minor, patch, number]: [u16; 4]) {
    let script = out.join("wwo-version.rc");
    let resource = out.join("wwo-version.res");
    let rc = format!(r#"#pragma code_page(65001)
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},{number}
PRODUCTVERSION {major},{minor},{patch},{number}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "ProductName", "WWO 1900\0"
            VALUE "FileDescription", "{label}\0"
            VALUE "ProductVersion", "{label}\0"
            VALUE "FileVersion", "{label}\0"
            VALUE "OriginalFilename", "wwo-map-lab.exe\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#);
    fs::write(&script, rc).unwrap();
    let compiler = env::var_os("RC").map(PathBuf::from).unwrap_or_else(|| {
        let kits = env::var_os("WindowsSdkDir").map(PathBuf::from).or_else(|| {
            env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Windows Kits/10"))
        });
        kits.and_then(|root| fs::read_dir(root.join("bin")).ok())
            .into_iter().flatten().filter_map(Result::ok)
            .map(|entry| entry.path().join("x64/rc.exe"))
            .filter(|exe| exe.is_file()).max().unwrap_or_else(|| "rc.exe".into())
    });
    let status = Command::new(compiler).args(["/nologo", "/fo"]).arg(&resource)
        .arg(&script).status().expect("Cannot start Windows SDK resource compiler");
    assert!(status.success(), "Cannot generate WWO Windows version resource");
    println!("cargo:rustc-link-arg-bin=wwo-map-lab={}", resource.display());
}
