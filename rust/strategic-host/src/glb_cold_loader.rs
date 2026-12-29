//! Resident catalog for the supplied rigid, vertex-coloured 1900 meshes.
//! The renderer calls this only when it creates a device. These assets are not
//! part of the existing camera/visibility-driven landmark streamer.
use bytemuck::{Pod, Zeroable};
use gltf::accessor::{DataType, Dimensions};
use serde_json::Value;
use std::{collections::BTreeMap, io};
use wgpu::util::DeviceExt;

struct Pack {
    id: &'static str,
    manifest: &'static [u8],
    files: &'static [(&'static str, &'static [u8])],
}
macro_rules! landmark_pack {
    ($dir:literal, $($file:literal,)+) => {
        Pack {
            id: concat!("landmarks-", $dir),
            manifest: include_bytes!(concat!("../../../assets/models/1900/landmarks/", $dir, "/manifest.json")),
            files: &[$(($file, include_bytes!(concat!("../../../assets/models/1900/landmarks/", $dir, "/", $file))),)+],
        }
    };
}
macro_rules! supercity_pack {
    ($dir:literal, $($file:literal,)+) => {
        Pack {
            id: concat!("supercities-", $dir),
            manifest: include_bytes!(concat!("../../../assets/models/1900/supercities/", $dir, "/manifest.json")),
            files: &[$(($file, include_bytes!(concat!("../../../assets/models/1900/supercities/", $dir, "/", $file))),)+],
        }
    };
}
include!("glb_cold_catalog.rs");

// Census identity, retired composite (if any), manifest city.
// Indo-Pacific IDs identify buildings and have no common city prefix.
pub(crate) const SUPERCITIES: [(&str, Option<&str>, &str); 32] = [
    ("reba:chandler:817", Some("london_landmark"), "London"),
    ("reba:chandler:1081", Some("paris_landmark"), "Paris"),
    ("reba:chandler:162", Some("berlin_landmark"), "Berlin"),
    ("reba:chandler:1508", Some("vienna_landmark"), "Vienna"),
    ("reba:chandler:1219", Some("saint_petersburg"), "圣彼得堡"),
    ("reba:chandler:952", Some("moscow"), "莫斯科"),
    ("reba:chandler:1202", Some("rome_landmark"), "罗马"),
    ("reba:chandler:623", Some("istanbul"), "君士坦丁堡"),
    ("reba:chandler:143", Some("beijing"), "Beijing"),
    ("reba:chandler:1282", Some("shanghai"), "Shanghai"),
    ("reba:chandler:1429", Some("tokyo"), "Tokyo"),
    ("reba:chandler:516", Some("guangzhou_hong_kong"), "Guangzhou"),
    ("reba:chandler:996", Some("new_york"), "New York"),
    ("reba:chandler:297", Some("chicago"), "Chicago"),
    ("reba:chandler:544", Some("hamburg_landmark"), "Hamburg"),
    ("reba:chandler:813", Some("liverpool_landmark"), "Liverpool"),
    ("reba:chandler:1240", Some("san_francisco"), "旧金山"),
    ("reba:chandler:202", Some("boston"), "波士顿"),
    ("reba:chandler:231", Some("buenos_aires"), "布宜诺斯艾利斯"),
    ("reba:chandler:1194", Some("rio_de_janeiro"), "里约热内卢"),
    ("reba:chandler:847", Some("madrid_landmark"), "马德里"),
    ("reba:chandler:57", Some("amsterdam_landmark"), "阿姆斯特丹"),
    ("reba:chandler:1527", Some("warsaw"), "华沙"),
    ("reba:chandler:229", Some("budapest"), "布达佩斯"),
    ("reba:chandler:958", Some("mumbai"), "孟买"),
    ("reba:chandler:249", Some("kolkata"), "加尔各答"),
    ("reba:chandler:1049", Some("osaka"), "大阪"),
    ("reba:chandler:1361", Some("sydney"), "悉尼"),
    ("reba:chandler:585", None, "香港"),
    ("reba:chandler:1302", Some("singapore"), "新加坡"),
    ("reba:chandler:246", Some("cairo"), "开罗"),
    ("reba:chandler:921", Some("mexico_city"), "墨西哥城"),
];

fn normalize_supercities(manifest: &mut Value) -> io::Result<()> {
    if manifest.get("models").is_some() {
        manifest["assets"] = manifest["models"].take();
    }
    let rows = manifest["assets"].as_array_mut().filter(|rows| rows.len() == 16)
        .ok_or_else(|| invalid("expected sixteen landmark groups per pack"))?;
    for row in rows {
        let city = SUPERCITIES.iter().find(|&&(_, _, name)| row["city"] == name)
            .ok_or_else(|| invalid(format!("unknown supercity for {}", row["id"])))?.0;
        let coordinate = |key: &str, alias: &str, limit: f64| {
            row.get(key).or_else(|| row.get(alias)).and_then(Value::as_f64)
                .filter(|v| v.abs() <= limit)
                .ok_or_else(|| invalid(format!("invalid {key} for {}", row["id"])))
        };
        let lon = coordinate("longitude", "lon", 180.)?;
        let lat = coordinate("latitude", "lat", 90.)?;
        row["city_key"] = city.into();
        row["anchor"] = serde_json::json!([lon, lat]);
        let filename = row["filename"].take();
        if row.get("file").is_none() { row["file"] = filename; }
        if row.get("file_size_bytes").is_none() {
            row["file_size_bytes"] = row.get("bytes").or_else(|| row.get("size_bytes"))
                .unwrap_or(&row["byte_size"]).clone();
        }
        // West Europe exports split flat-shaded vertices, three per triangle.
        if row.get("vertex_count").is_none() && row.get("vertices").is_none() {
            row["vertex_count"] = (3 * row["triangles"].as_u64().ok_or_else(|| invalid("missing triangles"))?).into();
        }
        if row.get("aabb").is_none() {
            let lo: [f64; 3] = serde_json::from_value(row["bbox"]["min"].clone())?;
            let hi: [f64; 3] = serde_json::from_value(row["bbox"]["max"].clone())?;
            let size = (glam::DVec3::from(hi) - glam::DVec3::from(lo)).to_array();
            row["aabb"] = serde_json::json!({"min":lo,"max":hi,"size":size});
        }
        if row.get("skirt_bottom_y_m").is_none() {
            row["skirt_bottom_y_m"] = (-0.35).into();
        }
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}
impl PackVertex {
    pub const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4];
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

/// Stable across pack reordering and city-kit additions. A collision is an
/// intake error, never an alias for a different mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GpuMeshId(pub u32);
fn mesh_id(pack: &str, asset: &str) -> GpuMeshId {
    let hash = pack
        .bytes()
        .chain([b'/'])
        .chain(asset.bytes())
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    GpuMeshId(hash)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshBounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

struct CpuMesh {
    vertices: Vec<PackVertex>,
    indices: Vec<u16>,
    bounds: MeshBounds,
    alpha_blend: bool,
}

// Local support points of the whole group. A composite has no reliable
// sub-mesh identity. Use drawn corners above the buried foundation only.
fn landmark_outline(mesh: &CpuMesh) -> std::sync::Arc<[[f32;3]]> {
    let mut points = Vec::with_capacity(17);
    let mut support = |axis: glam::Vec3| {
        let mut score = f32::NEG_INFINITY;
        let mut best = None;
        for &index in &mesh.indices {
            let p = mesh.vertices[index as usize].position;
            let d = axis.dot(glam::Vec3::from_array(p));
            if p[1] >= 0. && d > score {
                score = d;
                best = Some(p);
            }
        }
        if let Some(p) = best {
            if !points.contains(&p) { points.push(p); }
        }
    };
    support(glam::Vec3::Y);
    for i in 0..8 {
        let (s,c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        for y in [-0.65,0.65] { support(glam::Vec3::new(c,y,s)); }
    }
    points.into()
}

pub struct ResidentMesh {
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub(crate) vertex_range: std::ops::Range<u64>,
    pub(crate) index_range: std::ops::Range<u64>,
    pub index_count: u32,
    pub bounds: MeshBounds,
    pub alpha_blend: bool,
    pub(crate) stack: Option<[f32;3]>,
    pack: String,
    metadata: Value,
}

pub struct ColdMeshes {
    meshes: BTreeMap<GpuMeshId, ResidentMesh>,
    pub(crate) landmark_outlines: BTreeMap<GpuMeshId, std::sync::Arc<[[f32;3]]>>,
    manifests: BTreeMap<&'static str, Value>,
    pub(crate) landmark_upload_ms: f64,
}
impl ColdMeshes {
    pub const INDEX_FORMAT: wgpu::IndexFormat = wgpu::IndexFormat::Uint16;

    #[cfg(test)]
    pub fn upload(device: &wgpu::Device) -> io::Result<Self> {
        Self::upload_with_prefix(device,Vec::new()).map(|(_,catalogue)|catalogue)
    }

    // One GPU allocation for all immutable opening geometry. Mesh-local
    // indices are preserved by binding a separate vertex slice per draw.
    pub(crate) fn upload_with_prefix(device:&wgpu::Device,mut bytes:Vec<u8>)->io::Result<(wgpu::Buffer,Self)> {
        let mut pending = Vec::new();
        let mut landmark_outlines = BTreeMap::new();
        let mut landmark_upload_ms = 0.;
        let manifests = visit_catalog_timed(PACKS, &mut landmark_upload_ms, |id, label, meta, mut mesh| {
            // Forest transforms use the original vertex index as a tree ID.
            // All other meshes can share byte-identical corners. Remap in
            // source order so chimney anchors keep the original tie break.
            if !label.contains("global_forest_") {
                let mut lookup=std::collections::HashMap::<[u32;7],u16>::new();
                let mut remap=Vec::with_capacity(mesh.vertices.len());
                let mut unique=Vec::new();
                for v in mesh.vertices {
                    remap.push(*lookup.entry(bytemuck::cast(v)).or_insert_with(||{
                        unique.push(v);
                        (unique.len()-1) as u16
                    }));
                }
                for index in &mut mesh.indices { *index=remap[*index as usize]; }
                mesh.vertices=unique;
            }
            if label.starts_with("supercities-") {
                landmark_outlines.insert(id, landmark_outline(&mesh));
            }
            let mut append=|raw:&[u8]| {
                let start=bytes.len();
                bytes.extend_from_slice(raw);
                bytes.resize(bytes.len().next_multiple_of(4),0);
                start as u64..bytes.len() as u64
            };
            let vertices=append(bytemuck::cast_slice(&mesh.vertices));
            let indices=append(bytemuck::cast_slice(&mesh.indices));
            // Use the highest chimney cap of the actual mesh. Only the local
            // anchor survives upload, no second copy of the vertex stream.
            let stack = (label.ends_with("_factory") || label.ends_with("/site_heavy_mill")
                || label.ends_with("/site_coal_mine") || label.ends_with("/global_coal_mine_headframe")
                || label.ends_with("/unit_steam_train") || label.ends_with("/steam_locomotive_1900"))
                .then(|| {
                    let cap = mesh.vertices.iter().filter(|v| v.position[1] >= mesh.bounds.max[1] - 0.001)
                        .max_by(|a,b| a.position[2].total_cmp(&b.position[2])).unwrap();
                    cap.position
                });
            let pack=label.split_once('/').expect("catalog label includes pack").0.to_owned();
            pending.push((id,vertices,indices,mesh.indices.len() as u32,mesh.bounds,
                          mesh.alpha_blend,stack,pack,meta.clone()));
            Ok(())
        })?;
        let buffer=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label:Some("WWO resident map geometry"),contents:&bytes,
            usage:wgpu::BufferUsages::VERTEX|wgpu::BufferUsages::INDEX|wgpu::BufferUsages::STORAGE,
        });
        let meshes=pending.into_iter().map(|(id,vertex_range,index_range,index_count,bounds,alpha_blend,stack,pack,metadata)|{
            (id,ResidentMesh{vertices:buffer.clone(),indices:buffer.clone(),vertex_range,index_range,
                index_count,bounds,alpha_blend,stack,pack,metadata})
        }).collect();
        Ok((buffer,Self { meshes, manifests, landmark_upload_ms, landmark_outlines }))
    }

    pub fn id(&self, pack: &str, asset: &str) -> Option<GpuMeshId> {
        let id = mesh_id(pack, asset);
        let mesh = self.meshes.get(&id)?;
        (mesh.pack == pack && mesh.metadata["id"].as_str() == Some(asset)).then_some(id)
    }

    pub(crate) fn is_vehicle(&self,id:GpuMeshId) -> bool {
        self.meshes.get(&id).is_some_and(|m| m.pack=="ships_trains")
    }

    pub fn mesh(&self, id: GpuMeshId) -> Option<&ResidentMesh> {
        self.meshes.get(&id)
    }

    pub(crate) fn packs(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.manifests.keys().copied()
    }

    pub fn manifest(&self, pack: &str) -> Option<&Value> {
        self.manifests.get(pack)
    }

    /// Gate the lock instance, not the preload. Unknown sites fail closed.
    pub fn canal_lock_at(&self, site: &str, date: [u16; 3]) -> Option<GpuMeshId> {
        let rules = &self.manifest("resources_forts")?["history_and_placement"];
        if !lock_allowed(rules, site, date) {
            return None;
        }
        self.id("resources_forts", "canal_lock_gate_1900")
    }
}

pub(crate) fn lock_allowed(rules: &Value, site: &str, [year, month, day]: [u16; 3]) -> bool {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return false;
    }
    match site {
        "suez" => false,
        "kiel" => rules["kiel"]["operational_from_year"]
            .as_u64()
            .is_some_and(|first| u64::from(year) >= first),
        "panama" => rules["panama"]["operational_from_date"]
            .as_str()
            .is_some_and(|first| {
                let mut d = first.split('-').map(str::parse::<u16>);
                matches!((d.next(), d.next(), d.next(), d.next()),
                (Some(Ok(y)), Some(Ok(m)), Some(Ok(day0)), None)
                    if [year, month, day] >= [y, m, day0])
            }),
        _ => false,
    }
}

// Keep the four supplied manifests intact on disk. Adapt their spelling
// differences once, before applying the same geometry checks as other kits.
fn normalize_landmarks(manifest: &mut Value) -> io::Result<()> {
    let rows = manifest["assets"]
        .as_array_mut()
        .ok_or_else(|| invalid("missing landmarks"))?;
    for row in rows.iter_mut() {
        if let Some(file) = row["file_name"].as_str() {
            let stem = file.strip_suffix(".glb")
                .ok_or_else(|| invalid("invalid landmark name"))?;
            row["id"] = stem.into();
            row["file"] = row["file_name"].clone();
            row["aabb"] = serde_json::json!({
                "min": row["bbox_min_xyz"], "max": row["bbox_max_xyz"], "size": row["bbox_size_xyz"]
            });
            row["skirt_depth_m"] = row["skirt_depth"].clone();
        } else {
            let bbox = row.get("bounding_box").unwrap_or(&row["bbox"]);
            let dims = bbox.get("size").unwrap_or(&bbox["dimensions"]);
            row["aabb"] = serde_json::json!({"min":bbox["min"], "max":bbox["max"], "size":dims});
            row["skirt_bottom_y_m"] = row["skirt"]["bottom_y"].clone();
        }
        if row.get("file_size_bytes").is_none() {
            row["file_size_bytes"] = row.get("bytes").unwrap_or(&row["size_bytes"]).clone();
        }
    }
    rows.retain(|row| !SUPERCITIES.iter().any(|&(_, old, _)| old.is_some_and(|id| row["id"] == id)));
    Ok(())
}

// Keep existing city-kit handles stable. The refit manifest supersedes the
// three original forest records and supplies the six new street meshes.
fn apply_refit(manifest: &mut Value) -> io::Result<()> {
    let refit: Value = serde_json::from_slice(include_bytes!(
        "../../../assets/models/1900/diorama-refit-v2/manifest.json"
    )).map_err(io::Error::other)?;
    let rows = manifest["assets"].as_array_mut().ok_or_else(|| invalid("missing city kits"))?;
    for asset in refit["assets"].as_array().ok_or_else(|| invalid("missing refit assets"))? {
        let mut row = asset.clone();
        row["file_size_bytes"] = asset["bytes"].clone();
        row["vertex_count"] = asset["vertices_with_normal_color_splits"].clone();
        row["skirt_bottom_y_m"] = asset["skirt_bottom_y"].clone();
        row["aabb"] = serde_json::json!({
            "min":asset["aabb_min_y_up"],"max":asset["aabb_max_y_up"],"size":asset["dimensions_xyz"]
        });
        if let Some(old) = rows.iter_mut().find(|old| old["id"] == asset["id"]) {
            row["file"] = old["file"].clone();
            *old = row;
        } else {
            rows.push(row);
        }
    }
    Ok(())
}

#[cfg(test)]
fn visit_catalog(
    packs: &[Pack],
    consume: impl FnMut(GpuMeshId, &str, &Value, CpuMesh) -> io::Result<()>,
) -> io::Result<BTreeMap<&'static str, Value>> {
    visit_catalog_timed(packs, &mut 0., consume)
}

fn visit_catalog_timed(
    packs: &[Pack],
    landmark_upload_ms: &mut f64,
    mut consume: impl FnMut(GpuMeshId, &str, &Value, CpuMesh) -> io::Result<()>,
) -> io::Result<BTreeMap<&'static str, Value>> {
    let mut manifests = BTreeMap::new();
    let mut ids = BTreeMap::new();
    for pack in packs {
        let start = std::time::Instant::now();
        let mut manifest: Value = serde_json::from_slice(pack.manifest).map_err(io::Error::other)?;
        if pack.id.starts_with("landmarks-") {
            normalize_landmarks(&mut manifest)?;
        } else if pack.id.starts_with("supercities-") {
            normalize_supercities(&mut manifest)?;
        } else if pack.id == "city_kits" {
            apply_refit(&mut manifest)?;
        }
        let assets = manifest["assets"]
            .as_array()
            .ok_or_else(|| invalid("missing assets"))?;
        let mut files: BTreeMap<_, _> = pack.files.iter().copied().collect();
        if files.len() != pack.files.len() || files.len() != assets.len() {
            return Err(invalid(format!("{}: embedded file list mismatch", pack.id)));
        }
        for meta in assets {
            let asset = meta["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("missing asset ID"))?;
            let id = mesh_id(pack.id, asset);
            let label = format!("{}/{}", pack.id, asset);
            if ids.insert(id, label.clone()).is_some() {
                return Err(invalid(format!("{label}: duplicate mesh ID")));
            }
            let path = if let Some(file) = meta["filename"].as_str() {
                format!("models/{file}")
            } else {
                meta["file"]
                    .as_str()
                    .ok_or_else(|| invalid("missing asset file"))?
                    .to_owned()
            };
            let bytes = files
                .remove(path.as_str())
                .ok_or_else(|| invalid(format!("{label}: missing embedded asset {path}")))?;
            let mesh = decode(bytes)
                .and_then(|mesh| {
                    if matches!(pack.id, "world-kit" | "bridges-v1") {
                        // The kit records a local AABB and triangle count, without byte counts.
                        if meta["triangles"].as_u64() != Some(mesh.indices.len() as u64 / 3)
                            || !close(mesh.bounds.min[1], if pack.id == "bridges-v1" {-0.5} else if meta["group"] == "unit" {0.} else {-0.35})
                        {
                            return Err(invalid("kit triangles or datum mismatch"));
                        }
                        validate_bounds(&meta["bbox"], &mesh, false)?;
                    } else {
                        validate_manifest(meta, bytes.len(), &mesh)?;
                    }
                    Ok(mesh)
                })
                .map_err(|err| invalid(format!("{label}: {err}")))?;
            consume(id, &label, meta, mesh)?;
        }
        if pack.id.starts_with("landmarks-") || pack.id.starts_with("supercities-") {
            *landmark_upload_ms += start.elapsed().as_secs_f64() * 1000.;
        }
        if manifests.insert(pack.id, manifest).is_some() {
            return Err(invalid("duplicate pack ID"));
        }
    }
    Ok(manifests)
}

fn size(meta: &Value, primary: &str, alternate: &str) -> Option<usize> {
    usize::try_from(
        meta[primary]
            .as_u64()
            .or_else(|| meta[alternate].as_u64())?,
    )
    .ok()
}

fn close(a: f32, b: f64) -> bool {
    b.is_finite() && (f64::from(a) - b).abs() <= 0.0001
}

fn validate_bounds(bounds: &Value, mesh: &CpuMesh, size_required: bool) -> io::Result<()> {
    for (key, xyz) in [
        ("min", mesh.bounds.min),
        ("max", mesh.bounds.max),
        (
            "size",
            std::array::from_fn(|k| mesh.bounds.max[k] - mesh.bounds.min[k]),
        ),
    ] {
        if key == "size" && !size_required { continue; }
        let matches = bounds[key].as_array().is_some_and(|values| {
            values.len() == 3
                && xyz
                    .iter()
                    .zip(values)
                    .all(|(&a, b)| b.as_f64().is_some_and(|b| close(a, b)))
        });
        if !matches {
            return Err(invalid(format!(
                "manifest AABB {key} disagrees with geometry"
            )));
        }
    }
    Ok(())
}

fn validate_manifest(meta: &Value, length: usize, mesh: &CpuMesh) -> io::Result<()> {
    if size(meta, "file_size_bytes", "file_size_bytes") != Some(length)
        || size(meta, "vertex_count", "vertices") != Some(mesh.vertices.len())
        || size(meta, "triangle_count", "triangles") != Some(mesh.indices.len() / 3)
        || meta["index_count"]
            .as_u64()
            .is_some_and(|n| n != mesh.indices.len() as u64)
    {
        return Err(invalid(
            "file, vertex, index or triangle count disagrees with manifest",
        ));
    }
    let bounds = ["bounds_m", "aabb_m", "aabb"]
        .into_iter()
        .find_map(|key| meta.get(key))
        .ok_or_else(|| invalid("missing manifest AABB"))?;
    validate_bounds(bounds, mesh, true)?;
    let ground = meta["ground_datum_y_m"]
        .as_f64()
        .or_else(|| meta["ground_contact_y_m"].as_f64())
        .or_else(|| meta["waterline_y_m"].as_f64())
        .unwrap_or(0.0);
    let skirt = meta["skirt_bottom_y_m"]
        .as_f64()
        .or_else(|| {
            meta["skirt_depth_m"]
                .as_f64()
                .or_else(|| meta["draft_skirt_m"].as_f64())
                .map(|depth| ground - depth)
        })
        .unwrap_or(ground);
    if skirt > ground || !close(mesh.bounds.min[1], skirt) || f64::from(mesh.bounds.max[1]) < ground
    {
        return Err(invalid(
            "skirt or ground/water plane disagrees with manifest",
        ));
    }
    Ok(())
}

/// A fixed-size accessor reader. Bounds are checked against the buffer view,
/// not just against the enclosing GLB. Interleaved and planar views both work.
fn values<const N: usize>(
    accessor: gltf::Accessor<'_>,
    bin: &[u8],
    ty: DataType,
    dims: Dimensions,
    normalized: bool,
) -> io::Result<Vec<[u8; N]>> {
    if accessor.data_type() != ty
        || accessor.dimensions() != dims
        || accessor.normalized() != normalized
        || accessor.sparse().is_some()
    {
        return Err(invalid("unsupported vertex/index accessor layout"));
    }
    let view = accessor
        .view()
        .ok_or_else(|| invalid("missing accessor view"))?;
    let stride = view.stride().unwrap_or(N);
    let start = accessor.offset();
    let count = accessor.count();
    let bytes = bin
        .get(
            view.offset()
                ..view
                    .offset()
                    .checked_add(view.length())
                    .ok_or_else(|| invalid("overflowing buffer view"))?,
        )
        .ok_or_else(|| invalid("buffer view out of range"))?;
    let end = count
        .checked_sub(1)
        .and_then(|x| x.checked_mul(stride))
        .and_then(|x| x.checked_add(start))
        .and_then(|x| x.checked_add(N));
    if stride < N || view.buffer().index() != 0 || end.is_none_or(|end| end > bytes.len()) {
        return Err(invalid("accessor out of bounds"));
    }
    Ok((0..count)
        .map(|i| {
            let pos = start + i * stride;
            let mut value = [0; N];
            value.copy_from_slice(&bytes[pos..pos + N]);
            value
        })
        .collect())
}
fn vec3(bytes: [u8; 12]) -> [f32; 3] {
    std::array::from_fn(|i| {
        let j = i * 4;
        f32::from_le_bytes([bytes[j], bytes[j + 1], bytes[j + 2], bytes[j + 3]])
    })
}

// Each pose has one vertex per triangle corner. The generator preserves
// corner order so the GPU can blend the four streams without remapping.
#[cfg(test)]
fn farm_poses() -> io::Result<[[Vec<PackVertex>; 4]; 4]> {
    macro_rules! pose {
        ($culture:literal, $season:literal) => {
            decode(include_bytes!(concat!(
                "../../../assets/models/1900/farms-v1/", $culture, "_", $season, ".glb"
            )))?
        };
    }
    macro_rules! field {
        ($culture:literal) => {{
            let poses = [
                pose!($culture, "spring"), pose!($culture, "summer"),
                pose!($culture, "harvest"), pose!($culture, "fallow"),
            ];
            let count = poses[0].vertices.len();
            for mesh in &poses {
                if !(300..=480).contains(&count) || mesh.vertices.len() != count
                    || mesh.indices.iter().copied().ne(0..count as u16)
                {
                    return Err(invalid("incompatible seasonal farm topology"));
                }
            }
            poses.map(|mesh| mesh.vertices)
        }};
    }
    Ok([field!("hedgerow"), field!("paddy"), field!("prairie"), field!("terrace")])
}

#[test]
fn farm_meshes_share_seasonal_topology() {
    for poses in farm_poses().unwrap() {
        for pose in &poses {
            assert!(pose.iter().all(|v| v.position[0].abs() <= 200. && v.position[2].abs() <= 200.));
            assert!(pose.iter().any(|v| v.position[1] == -3.));
        }
        for i in 0..4 {
            assert!(poses[i].iter().zip(&poses[(i + 1) % 4])
                .any(|(a, b)| a.position != b.position && a.color != b.color));
        }
    }
}

fn decode(bytes: &[u8]) -> io::Result<CpuMesh> {
    use gltf::{
        buffer::Source,
        material::AlphaMode,
        mesh::Mode,
    };
    let container = gltf::binary::Glb::from_slice(bytes).map_err(io::Error::other)?;
    if container.header.version != 2 || container.header.length as usize != bytes.len() {
        return Err(invalid("invalid GLB version or size"));
    }
    let glb = gltf::Gltf::from_slice(&container.json).map_err(io::Error::other)?;
    let bin = container
        .bin
        .as_deref()
        .ok_or_else(|| invalid("no GLB BIN chunk"))?;
    let mut buffers = glb.buffers();
    let buffer = buffers
        .next()
        .ok_or_else(|| invalid("no geometry buffer"))?;
    if buffers.next().is_some()
        || !matches!(buffer.source(), Source::Bin)
        || bin
            .len()
            .checked_sub(buffer.length())
            .is_none_or(|padding| padding > 3)
        || glb.textures().next().is_some()
        || glb.images().next().is_some()
        || glb.skins().next().is_some()
        || glb.animations().next().is_some()
        || glb.extensions_required().next().is_some()
        || glb.nodes().len() != 1
        || glb.meshes().len() != 1
        || glb.scenes().len() != 1
    {
        return Err(invalid("GLB is not a self-contained single rigid mesh"));
    }
    let scene = glb
        .default_scene()
        .ok_or_else(|| invalid("GLB has no default scene"))?;
    let mut nodes = scene.nodes();
    let node = nodes
        .next()
        .ok_or_else(|| invalid("GLB has no root node"))?;
    if nodes.next().is_some()
        || node.children().next().is_some()
        || node.transform().matrix() != glam::Mat4::IDENTITY.to_cols_array_2d()
    {
        return Err(invalid("expected a baked identity root"));
    }
    let mesh = node
        .mesh()
        .ok_or_else(|| invalid("GLB has no linked mesh"))?;
    let mut out = CpuMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        bounds: MeshBounds {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        },
        alpha_blend: false,
    };
    let bin = &bin[..buffer.length()];
    for primitive in mesh.primitives() {
        let material = primitive.material();
        let blend = material.alpha_mode() == AlphaMode::Blend;
        if primitive.mode() != Mode::Triangles
            || primitive.morph_targets().next().is_some()
            || material.alpha_mode() == AlphaMode::Mask
            || (!out.vertices.is_empty() && out.alpha_blend != blend)
        {
            return Err(invalid("expected rigid triangles with a common blend mode"));
        }
        out.alpha_blend = blend;
        append_primitive(&mut out, primitive, bin)?;
    }
    if out.indices.is_empty() {
        return Err(invalid("GLB mesh is empty"));
    }
    Ok(out)
}

// The two-sided instance pipeline shares one draw per rigid mesh. Bake each
// primitive's linear glTF factor before packing into the GPU's RGBA8 stream.
fn base_color(factor: [f32; 4], color: [f32; 4]) -> [u8; 4] {
    std::array::from_fn(|i| (factor[i] * color[i] * 255.).round() as u8)
}

fn append_primitive(out: &mut CpuMesh, primitive: gltf::Primitive<'_>, bin: &[u8]) -> io::Result<()> {
    use gltf::mesh::Semantic;
    let factor = primitive.material().pbr_metallic_roughness().base_color_factor();
    let attr = |sem| {
        primitive
            .get(&sem)
            .ok_or_else(|| invalid("missing mesh attribute"))
    };
    let index = primitive
        .indices()
        .ok_or_else(|| invalid("missing uint16 indices"))?;
    let positions = values::<12>(
        attr(Semantic::Positions)?,
        bin,
        DataType::F32,
        Dimensions::Vec3,
        false,
    )?;
    let normals = values::<12>(
        attr(Semantic::Normals)?,
        bin,
        DataType::F32,
        Dimensions::Vec3,
        false,
    )?;
    let colors: Vec<[f32; 4]> = if let Some(accessor) = primitive.get(&Semantic::Colors(0)) {
        if accessor.normalized() != (accessor.data_type() != DataType::F32) {
            return Err(invalid("invalid COLOR_0 normalization"));
        }
        primitive.reader(|_| Some(bin)).read_colors(0)
            .ok_or_else(|| invalid("invalid COLOR_0"))?.into_rgba_f32().collect()
    } else {
        vec![[1.; 4]; positions.len()]
    };
    let indices: Vec<_> = values::<2>(index, bin, DataType::U16, Dimensions::Scalar, false)?
        .into_iter()
        .map(u16::from_le_bytes)
        .collect();
    if positions.len() != normals.len()
        || positions.len() != colors.len()
        || out.vertices.len() + positions.len() > (usize::from(u16::MAX) + 1)
        || indices.len() % 3 != 0
        || indices.iter().any(|&i| usize::from(i) >= positions.len())
    {
        return Err(invalid("invalid vertex or triangle count"));
    }
    let base = out.vertices.len();
    out.indices.extend(indices.into_iter().map(|i| (base + usize::from(i)) as u16));
    let bounds = &mut out.bounds;
    for ((position, normal), color) in positions.into_iter().zip(normals).zip(colors) {
        let position = vec3(position);
        let normal = vec3(normal);
        if position.iter().chain(&normal).any(|v| !v.is_finite())
            || (glam::Vec3::from_array(normal).length_squared() - 1.0).abs() > 0.01
        {
            return Err(invalid("non-finite position or non-unit normal"));
        }
        for (i, value) in position.into_iter().enumerate() {
            bounds.min[i] = bounds.min[i].min(value);
            bounds.max[i] = bounds.max[i].max(value);
        }
        out.vertices.push(PackVertex {
            position,
            normal,
            color: base_color(factor, color),
        });
    }
    Ok(())
}

/// CPU counterpart of the resident metadata table for scene tests without a device.
#[cfg(test)]
pub(crate) fn scene_fixture() -> Vec<(GpuMeshId, MeshBounds, Value)> {
    let mut rows = Vec::new();
    visit_catalog(PACKS, |id, _, meta, mesh| {
        rows.push((id, mesh.bounds, meta.clone()));
        Ok(())
    }).unwrap();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const P77_PACKS: [&str; 4] = [
        "supercities-americas-v1",
        "supercities-europe-tier2-v1",
        "supercities-indo-pacific-v1",
        "supercities-maritime-v1",
    ];

    #[test]
    fn p77_manifest_files_match_coloured_geometry_and_coordinates() {
        let mut count = 0;
        let mut bytes = 0;
        for pack in PACKS.iter().filter(|p| P77_PACKS.contains(&p.id)) {
            // Exercise the same embedded-file lookup, texture rejection, byte counts
            // and geometry bounds as device creation.
            visit_catalog(std::slice::from_ref(pack), |_, label, meta, mesh| {
                let [lon, lat]: [f64; 2] = serde_json::from_value(meta["anchor"].clone())?;
                assert!(lon.abs() <= 180. && lat.abs() <= 90., "{label}");
                assert_eq!(meta["longitude"], lon);
                assert_eq!(meta["latitude"], lat);
                assert!((0..3).all(|i| mesh.bounds.min[i] < mesh.bounds.max[i]), "{label}");
                assert!(mesh.vertices.iter().any(|v| v.color != mesh.vertices[0].color), "{label}");
                bytes += meta["file_size_bytes"].as_u64().unwrap();
                count += 1;
                Ok(())
            }).unwrap();
        }
        assert_eq!((count, bytes), (64, 2_652_108));
    }

    #[test]
    fn p77_city_keys_and_mesh_ids_are_distinct_across_eight_packs() {
        let mut ids = std::collections::BTreeSet::new();
        let mut cities = BTreeMap::new();
        let mut added = BTreeMap::new();
        visit_catalog(PACKS, |_, label, meta, _| {
            // The scene also looks up plain IDs without the GPU pack namespace.
            assert!(ids.insert(meta["id"].as_str().unwrap().to_owned()), "{label}");
            let pack = label.split_once('/').unwrap().0;
            if pack.starts_with("supercities-") {
                let key = meta["city_key"].as_str().unwrap();
                *cities.entry(key.to_owned()).or_insert(0) += 1;
                if P77_PACKS.contains(&pack) {
                    added.insert(meta["city"].as_str().unwrap().to_owned(), key.to_owned());
                }
            }
            Ok(())
        }).unwrap();
        assert_eq!(cities.len(), 32);
        assert!(cities.values().all(|&n| n == 4));
        let expected = [
            ("旧金山", 1240), ("波士顿", 202), ("布宜诺斯艾利斯", 231), ("里约热内卢", 1194),
            ("马德里", 847), ("阿姆斯特丹", 57), ("华沙", 1527), ("布达佩斯", 229),
            ("孟买", 958), ("加尔各答", 249), ("大阪", 1049), ("悉尼", 1361),
            ("香港", 585), ("新加坡", 1302), ("开罗", 246), ("墨西哥城", 921),
        ];
        assert_eq!(added.len(), expected.len());
        for (city, number) in expected {
            assert_eq!(added[city], format!("reba:chandler:{number}"));
        }
    }

    #[test]
    fn p77_runtime_directories_exclude_previews_and_textures() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/1900");
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    dirs.push(path);
                    continue;
                }
                let name = entry.file_name();
                assert!(!name.to_string_lossy().eq_ignore_ascii_case("contact_sheet.png"), "{path:?}");
                let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
                assert!(!matches!(ext.to_str(), Some("png" | "jpg" | "jpeg" | "webp" | "dds" | "ktx" | "ktx2")), "{path:?}");
            }
        }
        for pack in PACKS.iter().filter(|p| P77_PACKS.contains(&p.id)) {
            let dir = root.join("supercities").join(pack.id.strip_prefix("supercities-").unwrap());
            for &(file, data) in pack.files {
                assert!(dir.join(file).is_file(), "{file}");
                assert!(data.len() <= 64 * 1024, "{file}");
            }
        }
    }

    #[test]
    fn linear_color_product_includes_alpha_and_defaults_to_white() {
        let factor = [0.5, 0.25, 1., 0.75];
        assert_eq!(base_color(factor, [0.5, 1., 0., 0.5]), [64, 64, 0, 96]);
        assert_eq!(base_color(factor, [1.; 4]), [128, 64, 255, 191]);
    }

    #[test]
    fn all_original_models_match_manifest_and_resident_layout() {
        let mut triangles = 0;
        let mut counts = BTreeMap::new();
        let mut gpu_bytes = 0;
        visit_catalog(PACKS, |_, label, _, mesh| {
            let pack = label.split_once('/').unwrap().0;
            *counts.entry(pack.to_owned()).or_insert(0) += 1;
            if pack.starts_with("landmarks-") || pack.starts_with("supercities-") {
                let first = mesh.vertices[0].color;
                assert!(mesh.vertices.iter().any(|v| v.color != first), "{label}");
                assert!(close(mesh.bounds.min[1], -0.35));
            }
            triangles += mesh.indices.len() / 3;
            gpu_bytes += std::mem::size_of_val(mesh.vertices.as_slice())
                + std::mem::size_of_val(mesh.indices.as_slice());
            Ok(())
        })
        .unwrap();
        assert_eq!(counts["world-kit"], 14);
        assert_eq!(counts["bridges-v1"], 4);
        assert_eq!(counts["ships_trains"], 8);
        assert_eq!(counts["resources_forts"], 10);
        assert_eq!(counts["city_kits"], 98);
        assert_eq!(counts.iter().filter(|(k,_)| k.starts_with("landmarks-")).map(|(_,v)| *v).sum::<usize>(),25);
        for pack in PACKS.iter().filter(|p| p.id.starts_with("supercities-")) {
            assert_eq!(counts[pack.id], 16);
        }
        assert_eq!(triangles, 114_807);
        assert_eq!(gpu_bytes, 8_801_254);
        assert_eq!(PackVertex::layout().array_stride, 28);
        assert_eq!(PackVertex::layout().attributes[2].offset, 24);
        assert_eq!(ColdMeshes::INDEX_FORMAT, wgpu::IndexFormat::Uint16);
    }

    #[test]
    #[ignore = "requires a Vulkan device for the full 1900 cold upload"]
    fn cold_upload_resides_on_device_for_all_models() {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })).expect("Vulkan adapter");
        let (device, _queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor::default(), None,
        )).unwrap();
        let resident = ColdMeshes::upload(&device).unwrap();
        assert_eq!(resident.meshes.len(), 288);
        let mut counts = BTreeMap::new();
        let mut indices = 0usize;
        for mesh in resident.meshes.values() {
            assert!(mesh.vertices.size() > 0 && mesh.vertices.usage().contains(wgpu::BufferUsages::VERTEX));
            assert!(mesh.indices.size() >= u64::from(mesh.index_count) * 2);
            assert!(mesh.indices.usage().contains(wgpu::BufferUsages::INDEX));
            *counts.entry(mesh.pack.as_str()).or_insert(0usize) += 1;
            indices += mesh.index_count as usize;
        }
        assert_eq!((counts["ships_trains"], counts["resources_forts"], counts["city_kits"]), (8, 10, 98));
        assert_eq!(indices, 114_807 * 3);
        eprintln!("Vulkan {} resident={} packs={counts:?} triangles={}",
            adapter.get_info().name, resident.meshes.len(), indices / 3);
    }

    #[test]
    fn durable_ids_do_not_depend_on_pack_order() {
        let mut identities = BTreeMap::new();
        visit_catalog(PACKS, |id, label, _, _| {
            identities.insert(label.to_owned(), id);
            Ok(())
        })
        .unwrap();
        for pack in PACKS.iter().rev() {
            visit_catalog(std::slice::from_ref(pack), |id, label, _, _| {
                assert_eq!(identities.remove(label), Some(id));
                Ok(())
            })
            .unwrap();
        }
        assert!(identities.is_empty());
    }

    #[test]
    fn historical_lock_rules_and_attachments_survive_intake() {
        let packs = visit_catalog(PACKS, |_, _, _, _| Ok(())).unwrap();
        let rules = &packs["resources_forts"]["history_and_placement"];
        assert!(!lock_allowed(rules, "panama", [1900, 1, 1]));
        assert!(!lock_allowed(rules, "panama", [1914, 8, 14]));
        assert!(lock_allowed(rules, "panama", [1914, 8, 15]));
        assert!(!lock_allowed(rules, "suez", [2000, 1, 1]));
        assert!(lock_allowed(rules, "kiel", [1900, 1, 1]));
        assert!(!lock_allowed(rules, "unknown", [2000, 1, 1]));
        let vehicles = &packs["ships_trains"];
        let assets = vehicles["assets"].as_array().unwrap();
        let model = |id| {
            assets
                .iter()
                .find(|row| row["id"].as_str() == Some(id))
                .unwrap()
        };
        let ship = model("cargo_steamer_1900");
        assert_eq!(ship["wake_instance"]["asset"], "ship_wake_plane");
        assert_eq!(ship["smoke_emitters"].as_array().unwrap().len(), 1);
        assert_eq!(
            model("steam_locomotive_1900")["couplers"]["rear"][2].as_f64(),
            Some(-10.0)
        );
        assert_eq!(
            vehicles["train_coupling"]["pairwise_center_spacing_m"]
                .as_array()
                .unwrap()
                .len(),
            9
        );
    }

    #[test]
    fn rejects_truncated_glb_and_wrong_manifest_size_or_skirt() {
        let pack = &PACKS[0];
        let original = pack.files[0].1;
        assert!(decode(&original[..original.len() - 1]).is_err());
        let mesh = decode(original).unwrap();
        let catalog: Value = serde_json::from_slice(pack.manifest).unwrap();
        let mut row = catalog["assets"][0].clone();
        assert!(validate_manifest(&row, original.len() + 1, &mesh).is_err());
        row["draft_skirt_m"] = Value::from(2.0);
        assert!(validate_manifest(&row, original.len(), &mesh).is_err());
    }
}
