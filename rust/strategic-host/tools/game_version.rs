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
        windows_properties(out, &label, [major, minor, patch, number], channel == "release");
    }
}

// A standard Windows SDK resource, linked only into the desktop game.
fn windows_properties(out: &Path, label: &str, [major, minor, patch, number]: [u16; 4], require_icon: bool) {
    let script = out.join("wwo-version.rc");
    let resource = out.join("wwo-version.res");
    let mut rc = format!(r#"#pragma code_page(65001)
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
    // The established WWO globe is a release input, not a new drawing or a
    // public-distribution grant. Use an explicitly supplied local copy, or
    // an authorized source-tree asset if one is available.
    println!("cargo:rerun-if-env-changed=WWO_ICON_FILE");
    let default_icon = PathBuf::from("../../assets/icons/WWO-Sphere.ico");
    let explicit_icon = env::var_os("WWO_ICON_FILE");
    let original = explicit_icon.as_ref().map(PathBuf::from).unwrap_or(default_icon);
    let has_icon = original.is_file();
    if has_icon {
        println!("cargo:rerun-if-changed={}", original.display());
    } else if let Some(parent) = original.parent().filter(|p| p.is_dir()) {
        // Watch the existing directory so adding the optional icon invalidates
        // a prior development build without probing a missing file forever.
        println!("cargo:rerun-if-changed={}", parent.display());
    }
    if require_icon || explicit_icon.is_some() {
        assert!(has_icon, "The historical WWO-Sphere.ico is required for this build; supply its authorized copy as WWO_ICON_FILE.");
    }
    if has_icon {
        let staged = out.join("wwo-sphere.ico");
        fs::copy(&original, &staged).expect("Cannot stage the established WWO globe icon");
        // Check the staged bytes, not just the path, so a substituted input
        // cannot produce a numbered release with a different visual identity.
        let proof = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "[BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($env:WWO_ICON_VERIFY))).Replace('-','')"])
            .env("WWO_ICON_VERIFY", &staged)
            .output().expect("Cannot verify the historical icon SHA-256");
        assert!(proof.status.success() && String::from_utf8_lossy(&proof.stdout).trim()
            .eq_ignore_ascii_case("61025e662c22f84bb07a2ac1232621c8d69227a6d60b7abe00ceae8e0be9e6bf"),
            "WWO-Sphere.ico differs from the historical icon");
        // ID 101 is read by both the winit window and the startup splash.
        // Windows' resource compiler preserves all native sizes from the ICO.
        rc.push_str("\n101 ICON \"wwo-sphere.ico\"\n");
    }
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
    let compiler = if compiler.is_relative() && compiler.components().count() > 1 {
        compiler.canonicalize().expect("Cannot resolve the Windows resource compiler")
    } else { compiler };
    let status = Command::new(compiler).current_dir(out).args(["/nologo", "/fo"]).arg(&resource)
        .arg(&script).status().expect("Cannot start Windows SDK resource compiler");
    assert!(status.success(), "Cannot generate WWO Windows version resource");
    println!("cargo:rustc-link-arg-bin=wwo-map-lab={}", resource.display());
}
