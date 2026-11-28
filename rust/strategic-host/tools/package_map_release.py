"""Package the retained regional map for the Windows game's versioned loader."""

import argparse
import json
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory


VERSION = "regional-2026-11-14"
LEGACY_SIGNATURE = b"WWOCM2\0\0"
TILE_SIGNATURE = b"WWORGN1\0"
ART = (
    "political-flags-hd.png",
    "galactic-chart.png",
)


def read_json(path):
    return json.loads(path.read_bytes())


def write_release_json(path, document):
    document["map_release"] = VERSION
    path.write_text(json.dumps(document, ensure_ascii=False, separators=(",", ":")),
                    encoding="utf-8")


def package(source, data, administrative_sources=None, registry=None):
    world = read_json(source / "world.json")
    paths = [tile["path"] for tile in world["tiles"]]
    if (len(paths) != 638 or len(set(paths)) != 638 or paths[0] != "world.wcm"
            or sum(name.startswith("tiles/r68-surface-") for name in paths) != 282
            or world["tiles"][0]["source"] != "World / R68 ETOPO relief"):
        raise ValueError("expected the retained 2026-11-14 regional map source")
    visuals = read_json(source / "political-flags.json")
    if [row["id"] for row in world["polities"]] != [row["id"] for row in visuals["polities"]]:
        raise ValueError("political visuals and map identities differ")
    administrative = None
    if administrative_sources is not None:
        from historical_admin_raster import AdministrativeLayer, write_tile
        administrative = AdministrativeLayer(world, administrative_sources, read_json(registry) if registry else world)

    maps = data / "maps"
    maps.mkdir(parents=True, exist_ok=True)
    release = maps / VERSION
    if release.exists():
        raise FileExistsError(release)
    with TemporaryDirectory(dir=maps) as temp:
        stage = Path(temp) / VERSION
        (stage / "tiles").mkdir(parents=True)
        for tile in world["tiles"]:
            name = tile["path"]
            path = Path(name)
            if path.suffix != ".wcm" or (name != "world.wcm" and path.parent != Path("tiles")):
                raise ValueError(f"invalid tile path {name}")
            with (source / path).open("rb") as original, (stage / path).open("wb") as output:
                signature = original.read(8)
                if signature != LEGACY_SIGNATURE and (administrative is None or signature != TILE_SIGNATURE):
                    raise ValueError(f"expected WWOCM2 in {name}")
                if administrative is not None and tile["ids"]:
                    write_tile(original, output, tile, administrative.raster(tile), TILE_SIGNATURE)
                    tile["mixed_admin_ids"] = True
                else:
                    output.write(TILE_SIGNATURE)
                    shutil.copyfileobj(original, output)
        for name in ART:
            if administrative is not None and (source / f"{name}.wwo").is_file():
                shutil.copyfile(source / f"{name}.wwo", stage / f"{name}.wwo")
                continue
            with (source / name).open("rb") as original, (stage / f"{name}.wwo").open("wb") as output:
                output.write(VERSION.encode("ascii"))
                shutil.copyfileobj(original, output)
        write_release_json(stage / "political-flags.json", visuals)
        write_release_json(stage / "world.json", world)
        stage.rename(release)
    return release


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("retained_map_data", type=Path)
    parser.add_argument("game_data", type=Path)
    parser.add_argument("--administrative-sources", type=Path, metavar="WORLD_MAP_DIRECTORY",
                        help="reuse the repository's historical geography and modern admin-1 fallback")
    parser.add_argument("--admin-registry", type=Path, metavar="PREVIOUS_WORLD_JSON",
                        help="carry forward the previous administrative ID registry")
    args = parser.parse_args()
    print(package(args.retained_map_data, args.game_data, args.administrative_sources, args.admin_registry))
