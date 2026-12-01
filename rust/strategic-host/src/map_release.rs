use crate::{compact::Pack, world::{Tile, World}};
use wwo_map_lab::diagnostics::{Diagnostic, DiagnosticReport};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};

pub const VERSION: &str = wwo_map_lab::administrative::REGIONAL_MAP_RELEASE;
pub const TILE_SIGNATURE: &[u8; 8] = b"WWORGN1\0";
const ART_FILES: [&str; 2] = [
    "political-flags-hd.png",
    "galactic-chart.png",
];

pub fn root(data: &Path) -> PathBuf {
    data.join("maps").join(VERSION)
}

pub fn open_art(root: &Path, name: &str) -> io::Result<BufReader<File>> {
    let path = root.join(format!("{name}.wwo"));
    let read = || {
        let mut file = File::open(&path)?;
        let mut version = [0; VERSION.len()];
        file.read_exact(&mut version)?;
        if version != VERSION.as_bytes() {
            return Err(io::Error::other("地图图像版本不匹配"));
        }
        Ok(BufReader::new(file))
    };
    read().map_err(|error| Diagnostic::error("MAP_ART_UNREADABLE", "map.art", "asset_load",
        "正式地图图像不可用", error).with_path(&path).with_record(name)
        .with_expected(VERSION).into_io())
}

fn valid_tile_path(index: usize, tile: &Tile) -> bool {
    let name = if index == 0 { tile.path.as_str() } else {
        tile.path.strip_prefix("tiles/").unwrap_or_default()
    };
    name.ends_with(".wcm")
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_+.".contains(&c))
}

fn catalogue_diagnostics(root: &Path, world: &World) -> DiagnosticReport {
    let path = root.join("world.json");
    let mut report = DiagnosticReport::new("preflight");
    if world.map_release != VERSION {
        report.push(Diagnostic::error("MAP_RELEASE_MISMATCH", "map.catalogue", "preflight",
            "正式地图不能绑定到当前程序", "地图目录版本不匹配")
            .with_path(&path).with_expected(VERSION).with_actual(&world.map_release));
    }
    let surfaces = world.tiles.iter().filter(|tile| tile.path.starts_with("tiles/r68-surface-")).count();
    if world.tiles.len() != 638 || world.tiles.first().is_none_or(|tile| tile.path != "world.wcm") || surfaces != 282 {
        report.push(Diagnostic::error("MAP_CATALOGUE_INCOMPLETE", "map.catalogue", "preflight",
            "地图分片覆盖不完整", "地图目录数量或首片身份不匹配")
            .with_path(&path).with_expected("638 tiles; first=world.wcm; 282 r68-surface tiles")
            .with_actual(format!("{} tiles; first={:?}; {surfaces} r68-surface tiles",
                world.tiles.len(), world.tiles.first().map(|tile| tile.path.as_str()))));
    }
    let mut paths = HashSet::new();
    for (index, tile) in world.tiles.iter().enumerate() {
        if !valid_tile_path(index, tile) || !paths.insert(&tile.path) {
            report.push(Diagnostic::error("MAP_TILE_PATH_INVALID", "map.catalogue", "preflight",
                "对应地图区域不能加载", "无效或重复的地图分片路径")
                .with_path(&path).with_record(format!("tiles[{index}] {}; level={}; core={:?}; bounds={:?}",
                    tile.path, tile.level, tile.core, tile.bounds)));
        }
    }
    report
}

/// Check every declared page header without decompressing map pixels.
pub(crate) fn preflight(root: &Path) -> DiagnosticReport {
    let mut report = DiagnosticReport::new("preflight");
    let path = root.join("world.json");
    match World::open(&path) {
        Ok(world) => {
            report.extend(catalogue_diagnostics(root, &world).diagnostics);
            let mut checked = HashSet::new();
            for (index, tile) in world.tiles.iter().enumerate() {
                if !valid_tile_path(index, tile) || !checked.insert(&tile.path) { continue; }
                let page = root.join(&tile.path);
                if let Err(error) = Pack::check_signature(&page, TILE_SIGNATURE) {
                    report.push(Diagnostic::error("MAP_TILE_UNREADABLE", "map.streaming", "preflight",
                        "进入对应区域时地图分片将无法加载", error)
                        .with_path(&page).with_record(format!("tiles[{index}] {}; level={}; core={:?}; bounds={:?}",
                            tile.path, tile.level, tile.core, tile.bounds)).with_dependency("world.json tiles")
                        .with_expected("WWORGN1"));
                }
            }
            if let Err(error) = crate::politics::PoliticalVisuals::open(root, &world) {
                if error.get_ref().is_some_and(|source| source.is::<DiagnosticReport>()) {
                    report.extend(DiagnosticReport::from_error("preflight", &error).diagnostics);
                } else {
                    report.push(Diagnostic::error("MAP_FLAGS_INVALID", "politics.flags", "preflight",
                        "政体旗帜无法绑定", error).with_path(&root.join("political-flags.json")));
                }
            }
        }
        Err(error) => {
            report.push(Diagnostic::error("MAP_WORLD_INVALID", "map.catalogue", "preflight",
                "正式地图目录与政区无法装配", error).with_path(&path).with_expected(VERSION));
            // The flag file is an independent input even when the world catalogue cannot be decoded.
            let path = root.join("political-flags.json");
            let result = File::open(&path).and_then(|file|
                serde_json::from_reader::<_, serde_json::Value>(BufReader::new(file)).map_err(io::Error::from));
            if let Err(error) = result {
                report.push(Diagnostic::error("MAP_FLAGS_INVALID", "politics.flags", "preflight",
                    "政体旗帜无法绑定", error).with_path(&path));
            }
        }
    }
    for name in ART_FILES {
        let path = root.join(format!("{name}.wwo"));
        match open_art(root, name) {
            Ok(file) => {
                let header = png::Decoder::new(file).read_info().map_err(io::Error::from).and_then(|reader| {
                    let info = reader.info();
                    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight
                        || (name == "political-flags-hd.png" && !matches!([info.width, info.height], [2048, 1024] | [4096, 2048])) {
                        return Err(io::Error::other(format!("unexpected PNG header: {}x{}, {:?}/{:?}",
                            info.width, info.height, info.color_type, info.bit_depth)));
                    }
                    Ok(())
                });
                if let Err(error) = header {
                    report.push(Diagnostic::error("MAP_ART_FORMAT_INVALID", "map.art", "preflight",
                        "正式地图图像无法上传", error).with_path(&path).with_record(name)
                        .with_expected(if name == "political-flags-hd.png" { "RGBA8; 2048x1024 or 4096x2048" } else { "RGBA8 PNG" }));
                }
            }
            Err(error) => report.extend(DiagnosticReport::from_error("preflight", &error).diagnostics),
        }
    }
    report
}

pub fn open(root: &Path) -> io::Result<World> {
    let path = root.join("world.json");
    let world = World::open(&path).map_err(|error|
        Diagnostic::error("MAP_WORLD_INVALID", "map.catalogue", "asset_load",
            "正式地图目录与政区无法装配", error).with_path(&path).with_expected(VERSION).into_io())?;
    let report = catalogue_diagnostics(root, &world);
    if report.has_errors() { return Err(report.into_io()); }
    Pack::check_signature(&root.join(&world.tiles[0].path), TILE_SIGNATURE)?;
    for name in ART_FILES { open_art(root, name)?; }
    Ok(world)
}

pub fn add_city_ground(world: &mut World, data: &Path) -> io::Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Catalogue { tiles: Vec<Tile> }

    let folder = data.join("city-overlays");
    let path = folder.join("catalogue.json");
    let file = File::open(&path).map_err(|error|io::Error::other(format!("{} · {error}",path.display())))?;
    let mut catalogue: Catalogue = serde_json::from_reader(file)?;
    let mut seen = HashSet::new();
    let mut warnings = Vec::new();
    for tile in &mut catalogue.tiles {
        if !tile.city || tile.level != 3 || tile.cover || tile.ids
            || tile.size.iter().any(|size| !(2..=1024).contains(size))
            || !tile.path.ends_with(".wcm")
            || !tile.path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
            || !seen.insert(tile.path.clone())
        {
            return Err(io::Error::other(format!("无效的城市分片 {}", tile.path)));
        }
        let path = folder.join(&tile.path);
        if let Err(error) = Pack::check_signature(&path, TILE_SIGNATURE) {
            warnings.push(format!("City ground {} · {error}", path.display()));
            continue;
        }
        tile.path = path.canonicalize()?.to_string_lossy().into_owned();
        tile.city_ink_only = true;
    }
    world.tiles.extend(catalogue.tiles.into_iter().filter(|tile| tile.city_ink_only));
    Ok(warnings)
}
