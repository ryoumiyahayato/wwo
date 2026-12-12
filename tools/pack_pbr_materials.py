"""Download 14 verified CC0 Poly Haven photogrammetry scans and pack them
for WWO runtime loading under data/materials/.

Outputs (all under --out-dir, default runtime data/materials):
  - terrain_albedo_height.png      (512 x 7168 RGBA8: RGB=albedo, A=height)
  - terrain_normal_rough_ao.png    (512 x 7168 RGBA8: R=nx, G=ny, B=rough, A=ao)
  - ocean_surface.png              (512 x 512  RGBA8: R=macro variation, G=nx, B=ny, A=polar floe)
  - manifest.json                  (layer layout + asset metadata)
  - ATTRIBUTION-CC0.md             (CC0 1.0 provenance record)
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import time
import urllib.request
from pathlib import Path

import numpy as np
from PIL import Image

TILE_SIZE = 512

# 14 global physical biome layers matching BIOME_* indices 0..13 in globe.wgsl / landscape.wgsl
LAYERS = [
    (0, "BIOME_FOREST_BROADLEAF", "leaves_forest_ground", "温带/阔叶林底 (Temperate Broadleaf Forest Floor)"),
    (1, "BIOME_FOREST_CONIFER", "forrest_ground_01", "寒带针叶林底 (Boreal Conifer Forest Floor)"),
    (2, "BIOME_RAINFOREST", "forest_floor", "热带雨林密冠底 (Tropical Rainforest Floor)"),
    (3, "BIOME_MEADOW", "grass_ground", "草甸/温带草原 (Temperate Meadow & Grassland)"),
    (4, "BIOME_SHRUB_STEPPE", "sparse_grass", "干旱草原/稀树灌丛 (Semi-Arid Steppe & Shrub)"),
    (5, "BIOME_FARMLAND", "dry_mud_field_001", "耕地农田 (Cultivated Farmland Soil)"),
    (6, "BIOME_HILL_EARTH", "rocky_terrain_02", "丘陵/缓坡土石过渡 (Hill Earth & Rocky Soil)"),
    (7, "BIOME_STEEP_ROCK", "cliff_side", "陡坡裸岩/悬崖 (Steep Exposed Cliff Rock)"),
    (8, "BIOME_TALUS_GRAVEL", "bicolour_gravel", "坡脚碎石堆/砾石滩 (Talus Scree & Gravel)"),
    (9, "BIOME_MARSH_WET", "aerial_mud_1", "沼泽/湿地泥滩 (Wetland Mud & Puddles)"),
    (10, "BIOME_SAND_DUNE", "coast_sand_01", "荒漠沙丘/海滩细沙 (Rippled Desert & Coastal Sand)"),
    (11, "BIOME_TUNDRA", "lichen_rock", "高寒冻土/苔原 (Alpine & Polar Tundra)"),
    (12, "BIOME_SNOW", "snow_field_aerial", "积雪/冰川 (Snowpack & Glacier)"),
    (13, "BIOME_URBAN", "cobblestone_floor_05", "城镇建成区底纹 (Urban Cobblestone Base)"),
]

MAP_TYPES = ["Diffuse", "nor_gl", "Rough", "Displacement", "AO"]


def fetch_json(url: str) -> dict:
    req = urllib.request.Request(url, headers={"User-Agent": "WWO-Phase2A-Packer/1.0"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())


def download_file(url: str, dest: Path) -> None:
    if dest.is_file() and dest.stat().st_size > 1024:
        return
    dest.parent.mkdir(parents=True, exist_ok=True)
    for attempt in range(3):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "WWO-Phase2A-Packer/1.0"})
            with urllib.request.urlopen(req, timeout=60) as resp:
                data = resp.read()
            tmp = dest.with_suffix(dest.suffix + ".part")
            tmp.write_bytes(data)
            tmp.replace(dest)
            return
        except Exception:
            if attempt == 2:
                raise
            time.sleep(1.5 * (attempt + 1))


def load_resized_rgb(path: Path, size: int = TILE_SIZE) -> np.ndarray:
    with Image.open(path) as im:
        rgb = im.convert("RGB")
        if rgb.size != (size, size):
            rgb = rgb.resize((size, size), Image.Resampling.LANCZOS)
        return np.asarray(rgb, dtype=np.uint8)


def load_resized_luma(path: Path, size: int = TILE_SIZE) -> np.ndarray:
    with Image.open(path) as im:
        gray = im.convert("L")
        if gray.size != (size, size):
            gray = gray.resize((size, size), Image.Resampling.LANCZOS)
        return np.asarray(gray, dtype=np.float32) / 255.0


def renormalize_normal_xy(path: Path, size: int = TILE_SIZE) -> tuple[np.ndarray, np.ndarray]:
    rgb = load_resized_rgb(path, size).astype(np.float32) / 255.0
    n = rgb * 2.0 - 1.0
    # Clamp Z positive so tangent-space normal always faces outward
    n[:, :, 2] = np.maximum(n[:, :, 2], 0.05)
    length = np.sqrt(np.sum(n * n, axis=2, keepdims=True))
    n /= np.maximum(length, 1e-5)
    nx = np.clip(np.round((n[:, :, 0] * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8)
    ny = np.clip(np.round((n[:, :, 1] * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8)
    return nx, ny


def normalize_height(disp: np.ndarray) -> np.ndarray:
    p2, p98 = np.percentile(disp, [2.0, 98.0])
    if p98 - p2 < 1e-4:
        norm = np.full_like(disp, 0.5)
    else:
        norm = np.clip((disp - p2) / (p98 - p2), 0.0, 1.0)
    # Keep within [16..240] so height-based splatting avoids hard clipping artifacts
    return np.clip(np.round(16.0 + norm * 224.0), 16, 240).astype(np.uint8)


def calibrate_wet_marsh_roughness(rough: np.ndarray, height_u8: np.ndarray) -> np.ndarray:
    """Wetlands keep matte hummocks (0.55..0.75) and reflective mud/puddle troughs (0.14..0.38)."""
    h = (height_u8.astype(np.float32) - 16.0) / 224.0
    trough = np.clip(1.0 - h, 0.0, 1.0)
    puddle = np.clip((trough - 0.38) / 0.42, 0.0, 1.0)
    calibrated = rough * 0.62 * (1.0 - puddle * 0.72) + 0.14 * puddle
    return np.clip(calibrated, 0.12, 0.78)


def build_seamless_ocean_surface(snow_height_u8: np.ndarray, size: int = TILE_SIZE) -> np.ndarray:
    """Build 512x512 seamless ocean_surface.png:
      R: macro variation (centered ~71 for chart_ocean compatibility)
      G: periodic multi-octave sea wave normal X (128 neutral)
      B: periodic multi-octave sea wave normal Y (128 neutral)
      A: seamless polar ice floe mask (135..240) derived from CC0 snow scan
    """
    rng = np.random.default_rng(190002)
    ky = np.fft.fftfreq(size)[:, None]
    kx = np.fft.rfftfreq(size)[None, :]
    k2 = kx * kx + ky * ky
    k = np.sqrt(k2)

    def periodic_fbm(f_min: float, f_max: float, slope_pow: float, amp: float) -> np.ndarray:
        phase = np.exp(1j * rng.uniform(0.0, 2.0 * math.pi, size=(size, size // 2 + 1)))
        mag = np.where((k >= f_min) & (k <= f_max), 1.0 / np.maximum(k, 1e-4) ** slope_pow, 0.0)
        # Mild directional swells mixed with isotropic cross waves
        aniso = 0.72 + 0.28 * np.cos(2.0 * np.arctan2(ky, kx + 1e-6) - 0.65)
        spec = mag * aniso * phase
        spec[0, 0] = 0.0
        field = np.fft.irfft2(spec, s=(size, size))
        std = float(np.std(field))
        return (field / max(std, 1e-6)) * amp

    # Multi-scale wave height field (100% periodic on [0, size))
    swell = periodic_fbm(2.0 / size, 24.0 / size, 1.45, 1.0)
    chop = periodic_fbm(18.0 / size, 96.0 / size, 1.15, 0.55)
    ripple = periodic_fbm(72.0 / size, 220.0 / size, 0.90, 0.25)
    height = swell + chop + ripple

    # Compute periodic finite-difference slope -> tangent wave normal (OpenGL +Y up)
    dh_dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5
    dh_dy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5
    slope_strength = 0.68
    nx = -dh_dx * slope_strength
    ny = -dh_dy * slope_strength
    nz = np.ones_like(nx)
    nlen = np.sqrt(nx * nx + ny * ny + nz * nz)
    nx /= nlen
    ny /= nlen

    # Macro ocean reflectance / bathymetry micro-variation centered near 71 (0.28)
    macro = periodic_fbm(1.0 / size, 10.0 / size, 1.3, 12.0)
    r_ch = np.clip(np.round(71.0 + macro), 36, 108).astype(np.uint8)
    g_ch = np.clip(np.round((nx * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8)
    b_ch = np.clip(np.round((ny * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8)

    # Polar ice floe mask from tiled periodic noise + CC0 snow height micro-relief
    floe_base = periodic_fbm(2.0 / size, 28.0 / size, 1.2, 1.0)
    snow_rel = (snow_height_u8.astype(np.float32) - 128.0) / 112.0
    floe = np.clip(186.0 + floe_base * 18.0 + snow_rel * 12.0, 136.0, 238.0)
    a_ch = np.round(floe).astype(np.uint8)

    return np.stack([r_ch, g_ch, b_ch, a_ch], axis=2)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path(r"D:\programs\WWO\wwo\local-artifacts\strategic-map-phase4\data\materials"),
    )
    parser.add_argument(
        "--cache-dir",
        type=Path,
        default=Path(r"D:\programs\WWO\.tmp-phase2a-pbr-dl"),
    )
    parser.add_argument("--keep-cache", action="store_true")
    args = parser.parse_args()

    out_dir: Path = args.out_dir
    cache_dir: Path = args.cache_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    cache_dir.mkdir(parents=True, exist_ok=True)

    albedo_height_layers = []
    normal_rough_ao_layers = []
    manifest_layers = []
    snow_height_for_ocean = None

    for idx, symbol, asset_id, zh_desc in LAYERS:
        print(f"[{idx:02d}/13] Fetching metadata & maps for {asset_id} ({symbol})...")
        files = fetch_json(f"https://api.polyhaven.com/files/{asset_id}")
        selected_urls = {}
        for mtype in MAP_TYPES:
            res_dict = files.get(mtype, {}).get("1k", {})
            fmt = "jpg" if "jpg" in res_dict else ("png" if "png" in res_dict else None)
            if not fmt:
                raise RuntimeError(f"{asset_id} missing 1k {mtype}")
            info = res_dict[fmt]
            url = info["url"]
            dest = cache_dir / asset_id / f"{mtype}_1k.{fmt}"
            download_file(url, dest)
            selected_urls[mtype] = {"url": url, "dest": dest, "raw_bytes": info["size"]}

        diffuse = load_resized_rgb(selected_urls["Diffuse"]["dest"])
        nx, ny = renormalize_normal_xy(selected_urls["nor_gl"]["dest"])
        rough = load_resized_luma(selected_urls["Rough"]["dest"])
        disp = load_resized_luma(selected_urls["Displacement"]["dest"])
        ao = load_resized_luma(selected_urls["AO"]["dest"])

        height_u8 = normalize_height(disp)
        if symbol == "BIOME_MARSH_WET":
            rough = calibrate_wet_marsh_roughness(rough, height_u8)
        if symbol == "BIOME_SNOW":
            snow_height_for_ocean = height_u8

        rough_u8 = np.clip(np.round(rough * 255.0), 0, 255).astype(np.uint8)
        ao_u8 = np.clip(np.round(ao * 255.0), 0, 255).astype(np.uint8)

        arr_a = np.dstack([diffuse, height_u8])
        arr_b = np.stack([nx, ny, rough_u8, ao_u8], axis=2)

        albedo_height_layers.append(arr_a)
        normal_rough_ao_layers.append(arr_b)
        manifest_layers.append(
            {
                "layer": idx,
                "symbol": symbol,
                "description": zh_desc,
                "polyhaven_id": asset_id,
                "source_url": f"https://polyhaven.com/a/{asset_id}",
                "license": "CC0 1.0",
            }
        )

    strip_a = np.vstack(albedo_height_layers)
    strip_b = np.vstack(normal_rough_ao_layers)
    assert strip_a.shape == (TILE_SIZE * len(LAYERS), TILE_SIZE, 4)
    assert strip_b.shape == (TILE_SIZE * len(LAYERS), TILE_SIZE, 4)

    path_a = out_dir / "terrain_albedo_height.png"
    path_b = out_dir / "terrain_normal_rough_ao.png"
    path_ocean = out_dir / "ocean_surface.png"

    print("Saving terrain_albedo_height.png ...")
    Image.fromarray(strip_a, mode="RGBA").save(path_a, optimize=True, compress_level=9)
    print("Saving terrain_normal_rough_ao.png ...")
    Image.fromarray(strip_b, mode="RGBA").save(path_b, optimize=True, compress_level=9)

    print("Generating ocean_surface.png ...")
    ocean_rgba = build_seamless_ocean_surface(snow_height_for_ocean)
    Image.fromarray(ocean_rgba, mode="RGBA").save(path_ocean, optimize=True, compress_level=9)

    manifest = {
        "format": "wwo-terrain-pbr-v1",
        "tile_size": TILE_SIZE,
        "layer_count": len(LAYERS),
        "arrays": {
            "albedo_height": {
                "file": "terrain_albedo_height.png",
                "channels": "RGB=Albedo (sRGB scan), A=Displacement/Height [16..240]",
                "size_bytes": path_a.stat().st_size,
            },
            "normal_rough_ao": {
                "file": "terrain_normal_rough_ao.png",
                "channels": "R=NormalX, G=NormalY (OpenGL tangent), B=Roughness, A=AO",
                "size_bytes": path_b.stat().st_size,
            },
            "ocean_surface": {
                "file": "ocean_surface.png",
                "channels": "R=Macro variation, G=WaveNormalX, B=WaveNormalY, A=Polar sea-ice floe",
                "size_bytes": path_ocean.stat().st_size,
            },
        },
        "layers": manifest_layers,
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    md_lines = [
        "# WWO Global Terrain PBR Material Pack — CC0 Attribution",
        "",
        "All 14 biome/surface texture sets in this pack are photogrammetry PBR scans from **Poly Haven** released under the **CC0 1.0 Universal (Public Domain)** license.",
        "",
        "| Layer | Symbol | Biome Role | Poly Haven ID | License | Source |",
        "|---:|---|---|---|---|---|",
    ]
    for item in manifest_layers:
        md_lines.append(
            f"| {item['layer']} | `{item['symbol']}` | {item['description']} | `{item['polyhaven_id']}` | CC0 1.0 | {item['source_url']} |"
        )
    md_lines.extend(
        [
            "",
            "`ocean_surface.png` combines periodic multi-octave ocean wave normals (`G,B`), macro ocean variation (`R`), and a polar sea-ice floe channel (`A`) derived from CC0 `snow_field_aerial` height detail.",
        ]
    )
    (out_dir / "ATTRIBUTION-CC0.md").write_text("\n".join(md_lines) + "\n", encoding="utf-8")

    total_bytes = sum(p.stat().st_size for p in out_dir.iterdir() if p.is_file())
    print(f"Packed materials total size: {total_bytes / (1024*1024):.2f} MiB ({total_bytes / 1e6:.2f} MB)")
    for p in sorted(out_dir.iterdir()):
        print(f"  {p.name:32s} {p.stat().st_size / (1024*1024):6.2f} MiB")

    if not args.keep_cache and cache_dir.exists():
        shutil.rmtree(cache_dir)
        print(f"Cleaned temporary download cache: {cache_dir}")


if __name__ == "__main__":
    main()
