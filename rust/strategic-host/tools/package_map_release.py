"""Package the retained regional map for the Windows game's versioned loader."""

import argparse
import json
import shutil
import struct
import zlib
from pathlib import Path, PurePosixPath
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile


VERSION = "regional-2026-11-14"
LEGACY_SIGNATURE = b"WWOCM2\0\0"
TILE_SIGNATURE = b"WWORGN1\0"
POLITICAL_BLOCK = "render/polity"
MIXED_ENCODING = "u16le_owner_historical_adm2"
REFINED_ENCODING = "u16le_owner_historical_admin_refined"
DELTA_DIRECTORY = "administrative-blocks"
ADMIN_CATALOGUE_KEYS = {"admin", "admin_id_registry", "admin_state", "administrative_places", "administrative_sources"}
ADMIN_TILE_KEYS = {"mixed_admin_ids", "refined_admin_rows"}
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


def without(document, keys):
    return {key: value for key, value in document.items() if key not in keys}


def read_wcm(source):
    length, = struct.unpack("<I", source.read(4))
    if length > 1024 * 1024:
        raise ValueError("invalid WCM index size")
    header = json.loads(source.read(length))
    payload = source.read()
    blocks = {}
    for key, (offset, size, metadata) in header["blocks"].items():
        if offset < 0 or size < 0 or offset + size > len(payload):
            raise ValueError(f"invalid WCM block {key}")
        blocks[key] = payload[offset:offset + size], metadata
    return header, blocks


def write_wcm(target, header, blocks):
    directory = {}
    offset = 0
    for key, (payload, metadata) in blocks.items():
        directory[key] = [offset, len(payload), metadata]
        offset += len(payload)
    data = json.dumps({**header, "blocks": directory}, separators=(",", ":")).encode("utf-8")
    target.write(TILE_SIGNATURE)
    target.write(struct.pack("<I", len(data)))
    target.write(data)
    for payload, _ in blocks.values():
        target.write(payload)


def read_regional_wcm(source, path):
    if source.read(8) != TILE_SIGNATURE:
        raise ValueError(f"expected WWORGN1 in {path}")
    return read_wcm(source)


def tile_path(name):
    path = PurePosixPath(name)
    if (path.as_posix() != name or path.suffix != ".wcm"
            or (name != "world.wcm" and path.parent != PurePosixPath("tiles"))
            or not all(c.isascii() and (c.isalnum() or c in "-_+.") for c in path.name)):
        raise ValueError(f"invalid tile path {name}")
    return path


def release_tiles(world):
    paths = [tile_path(tile["path"]).as_posix() for tile in world["tiles"]]
    if (len(paths) != 638 or len(set(paths)) != 638 or paths[0] != "world.wcm"
            or sum(name.startswith("tiles/r68-surface-") for name in paths) != 282
            or world["tiles"][0]["source"] != "World / R68 ETOPO relief"):
        raise ValueError("expected the retained 2026-11-14 regional map source")
    return world["tiles"]


def package(source, data, administrative_sources=None, registry=None, water_geometry=None):
    if administrative_sources is None:
        return package_tiles(source, data)
    path = water_geometry or source.parent.parent / "worldcrs84quad-15s-v2-hydrology/water-geometry.qwg"
    with path.open("rb") as water:
        return package_tiles(source, data, administrative_sources, registry, water)


def package_tiles(source, data, administrative_sources=None, registry=None, water=None):
    world = read_json(source / "world.json")
    tiles = release_tiles(world)
    visuals = read_json(source / "political-flags.json")
    if [row["id"] for row in world["polities"]] != [row["id"] for row in visuals["polities"]]:
        raise ValueError("political visuals and map identities differ")
    administrative = None
    if administrative_sources is not None:
        from historical_admin_raster import AdministrativeLayer, build_political_block
        administrative = AdministrativeLayer(world, administrative_sources, read_json(registry) if registry else world, water)

    maps = data / "maps"
    maps.mkdir(parents=True, exist_ok=True)
    release = maps / VERSION
    if release.exists():
        raise FileExistsError(release)
    with TemporaryDirectory(dir=maps) as temp:
        stage = Path(temp) / VERSION
        (stage / "tiles").mkdir(parents=True)
        for tile in tiles:
            name = tile["path"]
            with (source / name).open("rb") as original, (stage / name).open("wb") as output:
                signature = original.read(8)
                if signature != LEGACY_SIGNATURE and (administrative is None or signature != TILE_SIGNATURE):
                    raise ValueError(f"expected WWOCM2 in {name}")
                if administrative is not None and tile["ids"]:
                    header, blocks = read_wcm(original)
                    blocks[POLITICAL_BLOCK] = build_political_block(blocks[POLITICAL_BLOCK], tile, administrative)
                    write_wcm(output, header, blocks)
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


def administrative_tiles(base, world):
    old_tiles, tiles = release_tiles(base), release_tiles(world)

    if (base.get("map_release") != VERSION or base.keys() & (ADMIN_CATALOGUE_KEYS - {"admin"})
            or without(base, ADMIN_CATALOGUE_KEYS | {"tiles"}) != without(world, ADMIN_CATALOGUE_KEYS | {"tiles"})
            or not (world.get("admin_state") and world.get("admin_id_registry"))):
        raise ValueError("administrative blocks need the unmodified regional map catalogue")
    for old, tile in zip(old_tiles, tiles, strict=True):
        if (old.keys() & ADMIN_TILE_KEYS or without(old, ADMIN_TILE_KEYS) != without(tile, ADMIN_TILE_KEYS)
                or bool(tile.get("mixed_admin_ids")) != bool(old["ids"])):
            raise ValueError(f"administrative block catalogue differs from the base at {old['path']}")
    return tiles


def political_block_format(tile):
    width, height = tile["size"]
    if not all(type(size) is int and 0 < size <= 4096 for size in (width, height)):
        raise ValueError(f"unsupported political texture size in {tile['path']}")
    rows = tile.get("refined_admin_rows")
    if rows is None and tile["level"] != 0:
        return width * height * 8, {"encoding": MIXED_ENCODING}
    if type(rows) is int and tile["level"] == 0 and 0 <= rows <= 4096 - height:
        return width * (height + rows) * 8, {"encoding": REFINED_ENCODING, "extra_rows": rows}
    raise ValueError(f"invalid administrative refinement in {tile['path']}")


def inflate_politics(payload, expected):
    stream = zlib.decompressobj()
    pixels = stream.decompress(payload, expected + 1)
    if len(pixels) != expected or not stream.eof or stream.unused_data:
        raise ValueError("political block does not match its catalogue dimensions")
    return pixels


def validate_political_replacement(tile, before, after):
    size, meta = political_block_format(tile)
    if before[1] is not None or after[1] != meta:
        raise ValueError(f"incompatible political blocks in {tile['path']}")
    width, height = tile["size"]
    legacy = inflate_politics(before[0], width * height * 2)
    fixed = inflate_politics(after[0], size)
    original = width * height * 8
    historical = 1 if meta["encoding"] == REFINED_ENCODING else 2
    if fixed[:original:8] != legacy[::2] or fixed[historical:original:8] != legacy[1::2]:
        raise ValueError(f"legacy political pixels differ in {tile['path']}")
    if historical == 2 and (any(fixed[1::8]) or any(fixed[3::8])):
        raise ValueError(f"legacy political pixels exceed their original width in {tile['path']}")


def write_administrative_delta(base, candidate, output):
    candidate = candidate / "maps" / VERSION
    raw_catalogue = (candidate / "world.json").read_bytes()
    tiles = administrative_tiles(read_json(base / "world.json"), json.loads(raw_catalogue))
    if output.exists():
        raise FileExistsError(output)
    with TemporaryDirectory(dir=output.parent) as temp:
        pending = Path(temp) / output.name
        with ZipFile(pending, "x") as archive:
            archive.writestr(f"{DELTA_DIRECTORY}/world.json", raw_catalogue, ZIP_DEFLATED)
            for tile in tiles:
                name = tile["path"]
                with (base / name).open("rb") as before, (candidate / name).open("rb") as after:
                    if not tile["ids"]:
                        if before.read() != after.read():
                            raise ValueError(f"non-political tile differs in {name}")
                        continue
                    base_header, old = read_regional_wcm(before, name)
                    header, new = read_regional_wcm(after, name)
                political = new.pop(POLITICAL_BLOCK)
                validate_political_replacement(tile, old.pop(POLITICAL_BLOCK), political)
                if old != new or without(base_header, {"blocks"}) != without(header, {"blocks"}):
                    raise ValueError(f"non-political tile content differs in {name}")
                with archive.open(f"{DELTA_DIRECTORY}/{name}", "w") as member:
                    write_wcm(member, header, {POLITICAL_BLOCK: political})
        pending.rename(output)
    return output


def install_administrative_delta(base, data, patch):
    maps = data / "maps"
    release = maps / VERSION
    in_place = base.resolve() == release.resolve()
    backup = maps / f"{VERSION}-pre-administrative"
    if not in_place and release.exists():
        raise FileExistsError(release)
    if in_place and backup.exists():
        raise FileExistsError(backup)
    maps.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=maps) as temp, ZipFile(patch) as archive:
        catalogue = f"{DELTA_DIRECTORY}/world.json"
        if archive.getinfo(catalogue).file_size > 64 * 1024 * 1024:
            raise ValueError("administrative map catalogue is too large")
        raw_catalogue = archive.read(catalogue)
        tiles = administrative_tiles(read_json(base / "world.json"), json.loads(raw_catalogue))
        members = {catalogue} | {f"{DELTA_DIRECTORY}/{tile['path']}" for tile in tiles if tile["ids"]}
        if sorted(archive.namelist()) != sorted(members):
            raise ValueError("administrative archive members differ from the map catalogue")
        stage = Path(temp) / VERSION
        (stage / "tiles").mkdir(parents=True)
        map_files = {"world.json"} | {tile["path"] for tile in tiles}
        for source in base.rglob("*"):
            relative = source.relative_to(base)
            if source.is_file() and relative.as_posix() not in map_files:
                target = stage / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, target)
        (stage / "world.json").write_bytes(raw_catalogue)
        for tile in tiles:
            name = tile["path"]
            if not tile["ids"]:
                shutil.copy2(base / name, stage / name)
                continue
            member = archive.getinfo(f"{DELTA_DIRECTORY}/{name}")
            expected, _ = political_block_format(tile)
            if member.file_size > expected + 1024 * 1024:
                raise ValueError(f"administrative block is too large in {name}")
            with (base / name).open("rb") as original, archive.open(member) as packed, (stage / name).open("wb") as out:
                header, blocks = read_regional_wcm(original, name)
                new_header, new = read_regional_wcm(packed, name)
                if new.keys() != {POLITICAL_BLOCK} or without(header, {"blocks"}) != without(new_header, {"blocks"}):
                    raise ValueError(f"administrative block does not match {name}")
                validate_political_replacement(tile, blocks[POLITICAL_BLOCK], new[POLITICAL_BLOCK])
                blocks[POLITICAL_BLOCK] = new[POLITICAL_BLOCK]
                write_wcm(out, header, blocks)
        if in_place:
            release.rename(backup)
        try:
            stage.rename(release)
        except BaseException:
            if in_place:
                backup.rename(release)
            raise
    return release


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("retained_map_data", type=Path)
    parser.add_argument("game_data", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--administrative-sources", type=Path, metavar="WORLD_MAP_DIRECTORY",
                      help="reuse the repository's historical geography and sourced province/state references")
    mode.add_argument("--write-admin-delta", type=Path, metavar="ZIP",
                      help="write the administrative blocks from game_data against the installed regional base")
    mode.add_argument("--install-admin-delta", type=Path, metavar="ZIP",
                      help="merge the blocks into a full regional map in game_data; close the game first")
    parser.add_argument("--admin-registry", type=Path, metavar="PREVIOUS_WORLD_JSON",
                        help="carry forward the previous administrative ID registry")
    parser.add_argument("--water-geometry", type=Path, metavar="QWG",
                        help="mask administrative IDs with the released water geometry")
    args = parser.parse_args()
    if args.write_admin_delta:
        print(write_administrative_delta(args.retained_map_data, args.game_data, args.write_admin_delta))
    elif args.install_admin_delta:
        print(install_administrative_delta(args.retained_map_data, args.game_data, args.install_admin_delta))
    else:
        print(package(args.retained_map_data, args.game_data, args.administrative_sources, args.admin_registry, args.water_geometry))
