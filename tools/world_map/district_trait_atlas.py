"""Read the global district IDs used by strategic-host's DistrictRaster."""

import json
from pathlib import Path
import struct
import zlib

import numpy as np


def read_admin_grid(world_path: Path) -> np.ndarray:
    """Return north-to-south rows, west-to-east columns, with zero for no ID."""
    tiles = json.loads(world_path.read_bytes())["tiles"]
    page = next((p for p in tiles if p["level"] == 0 and p["ids"]), None)
    if not page or page["path"] != "world.wcm" or page["bounds"] != [-180, -90, 180, 90]:
        raise ValueError("missing or invalid global administrative page")
    width, height = page["size"]
    extra = page.get("refined_admin_rows", 0)
    if not (0 < width <= 4096 and 0 < height <= height + extra <= 4096):
        raise ValueError("invalid global administrative page dimensions")

    # Same index as package_map_release.read_wcm, reading only the political block.
    with world_path.with_name("world.wcm").open("rb") as source:
        if source.read(8) != b"WWORGN1\0":
            raise ValueError("invalid regional WCM signature")
        length, = struct.unpack("<I", source.read(4))
        if length > 1024 * 1024:
            raise ValueError("invalid WCM index size")
        offset, size, meta = json.loads(source.read(length))["blocks"]["render/polity"]
        start = 12 + length + offset
        if offset < 0 or size <= 0 or start + size > source.seek(0, 2):
            raise ValueError("invalid WCM political block")
        source.seek(start)
        compressed = source.read(size)

    encoding = (meta or {}).get("encoding")
    if encoding == "u16le_owner_adm2" and not extra:
        words, id_word = 2, 1
    elif encoding == "u16le_owner_historical_adm2" and not extra:
        words, id_word = 4, 2
    elif encoding == "u16le_owner_historical_admin_refined" and meta.get("extra_rows") == extra:
        words, id_word = 4, 1
    else:
        raise ValueError(f"invalid administrative encoding or extra rows: {encoding}")

    expected = width * (height + extra) * words * 2
    decoder = zlib.decompressobj()
    raw = decoder.decompress(compressed, expected + 1)
    if len(raw) != expected or not decoder.eof:
        raise ValueError("invalid WCM political block length")
    pixels = np.frombuffer(raw, dtype="<u2").reshape(height + extra, width, words)
    ids = pixels[:height, :, id_word]
    if encoding != "u16le_owner_historical_admin_refined":
        return ids.astype(np.uint16)

    # Each one-based patch points to four consecutive texels of four IDs each.
    patches = pixels[:height, :, 2:].view("<u4")[:, :, 0]
    subcells = pixels[height:].reshape(-1, 4)
    if patches.max() > len(subcells) // 4:
        raise ValueError("administrative patch outside the extra rows")
    grid = np.empty((height, 4, width, 4), dtype=np.uint16)
    grid[:] = ids[:, None, :, None]
    for y, row in enumerate(patches):
        x = np.flatnonzero(row)
        if x.size:
            first = (row[x] - 1) * 4
            for dy in range(4):
                grid[y, dy, x, :] = subcells[first + dy]
    return grid.reshape(height * 4, width * 4)
