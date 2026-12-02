#!/usr/bin/env python3
"""Restore only the official map pages required by historical_map_display_and_pick.

The release TAR is 873 MB; HTTP ranges retrieve 7.7 MB of original map files.
Offsets identify members of asset 750599396, not generated test substitutes.
Existing resources are reused. This subset is not a complete game installation.
"""
import argparse
import json
from pathlib import Path
from tempfile import NamedTemporaryFile
import tarfile
from urllib.request import Request, urlopen

URL = ("https://github.com/ryoumiyahayato/wwo/releases/download/"
       "rust-native-windows-20261115/wwo-rust-windows-runtime-20261115.tar")
TOTAL = 873_837_056
VERSION = "regional-2026-11-14"
WATER_URL = ("https://github.com/ryoumiyahayato/wwo/releases/download/"
             "global-shoreline-audit-20261120/water-geometry.qwg.zst")
# Original TAR header offsets and payload lengths, from its existing member index.
MEMBERS = [
    ("galactic-chart.png.wwo", 20713472, 278311),
    ("political-flags-hd.png.wwo", 21558272, 1149647),
    ("political-flags.json", 22708736, 138031),
    ("world.json", 22848000, 985436),
    ("world.wcm", 23834112, 2777510),
    ("tiles/r68-eastern-24--12.wcm", 105536000, 556547),
    ("tiles/r68-eastern-24--17.wcm", 106093568, 517754),
    ("tiles/r68-eastern-24--22.wcm", 106612224, 474073),
    ("tiles/r68-eastern-32-15.wcm", 110542848, 320257),
    ("tiles/r68-eastern-40-20.wcm", 115673088, 266764),
    ("tiles/r68-eastern-48-25.wcm", 118884864, 305622),
    ("tiles/r68-eastern-56-20.wcm", 121643008, 200007),
]


def validate(name, data, size):
    if len(data) != size:
        raise ValueError(f"Unexpected resource length: {name}")
    if name.endswith(".wcm") and not data.startswith(b"WWORGN1\0"):
        raise ValueError(f"Unexpected WCM version: {name}")
    if name.endswith(".wwo") and not data.startswith(VERSION.encode("ascii")):
        raise ValueError(f"Unexpected image version: {name}")
    if name.endswith(".json") and json.loads(data).get("map_release") != VERSION:
        raise ValueError(f"Unexpected catalogue version: {name}")


def restore(directory):
    root = directory / "maps" / VERSION
    for name, offset, size in MEMBERS:
        target = root / name
        if target.is_file():
            validate(name, target.read_bytes(), size)
            continue
        end = offset + 512 + size - 1
        request = Request(URL, headers={"Range": f"bytes={offset}-{end}",
                                        "Accept-Encoding": "identity"})
        with urlopen(request, timeout=45) as response:
            if response.status != 206 or response.headers.get("Content-Range") != f"bytes {offset}-{end}/{TOTAL}":
                raise RuntimeError("Official archive did not honor the bounded range; body not downloaded")
            payload = response.read(size + 513)
        if len(payload) != size + 512:
            raise ValueError("Incomplete official TAR member")
        member = tarfile.TarInfo.frombuf(payload[:512], "utf-8", "strict")
        if not member.isfile() or member.name != f"data/maps/{VERSION}/{name}" or member.size != size:
            raise ValueError("Official TAR header differs from the expected member")
        data = payload[512:]
        validate(name, data, size)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    print(f"Ready: {len(MEMBERS)} official map test files ({sum(m[2] for m in MEMBERS)} bytes)")


def restore_water(directory):
    from zstandard import ZstdDecompressor

    target = directory / "worldcrs84quad-15s-v2-hydrology" / "water-geometry.qwg"
    if target.is_file():
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=target.parent, delete=False) as output:
        partial = Path(output.name)
        try:
            with urlopen(WATER_URL, timeout=120) as source:
                ZstdDecompressor().copy_stream(source, output)
            output.close()
            partial.replace(target)
        finally:
            output.close()
            partial.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, default=Path("rust/data"))
    parser.add_argument("--water-only", action="store_true",
                        help="Restore the published QWG required by army and naval integration tests.")
    args = parser.parse_args()
    (restore_water if args.water_only else restore)(args.data)
