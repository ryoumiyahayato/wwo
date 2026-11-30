"""Restore only the official R14 city parcel metadata used by the native host."""
import argparse
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
from urllib.request import urlopen
from zipfile import ZipFile

RELEASE = ("https://github.com/ryoumiyahayato/wwo/releases/download/"
           "wwo-world-wonders-city-r14-20261129/world-wonders-city-r14.zip")
DIGEST = "1017067162da76b7e982f24eabde1b0ec6325b61c3769e8c67795ef7f12272c2"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--archive", type=Path, help="Use an already downloaded R14 release archive")
    args = parser.parse_args()
    root = args.data / "city-models"
    if root.exists():
        parser.error(f"{root} already exists; select a fresh runtime directory")
    if args.archive:
        data = args.archive.read_bytes()
    else:
        with urlopen(RELEASE, timeout=120) as response:
            data = response.read()
    if hashlib.sha256(data).hexdigest() != DIGEST:
        raise ValueError("unexpected R14 archive SHA-256")
    files = {}
    with ZipFile(io.BytesIO(data)) as archive:
        names = [n for n in archive.namelist() if PurePosixPath(n).parts[-2:] == ("city-models", "catalogue.json")]
        if len(names) != 1:
            raise ValueError(f"expected one official catalogue, got {names}")
        raw = archive.read(names[0])
        catalogue = json.loads(raw)
        for city in catalogue["cities"]:
            plan = city.get("plan")
            if not plan:
                continue
            if PurePosixPath(plan).name != plan or plan in files:
                raise ValueError(f"ambiguous city plan {plan}")
            # The release generator copies the exact plan metadata into the
            # catalogue. Cross-check it wherever R14 ships a revised plan.
            member = str(PurePosixPath(names[0]).parent / plan)
            reserves = city.get("reserves")
            if member in archive.namelist():
                metadata = json.loads(archive.read(member))["wwo"]
                if metadata["city_id"] != city["id"] or reserves is not None and metadata.get("reserves", []) != reserves:
                    raise ValueError(f"R14 parcel metadata differs for {plan}")
                reserves = metadata.get("reserves", [])
            if reserves is None:
                raise ValueError(f"official reserve inventory missing for {city['id']}")
            files[plan] = {"wwo": {"city_id": city["id"], "reserves": reserves}}
    count = sum(len(plan["wwo"]["reserves"]) for plan in files.values())
    if len(catalogue["cities"]) != 300 or count == 0:
        raise ValueError("incomplete 300-city release")
    root.mkdir(parents=True)
    (root / "catalogue.json").write_bytes(raw)
    for name, plan in files.items():
        (root / name).write_text(json.dumps(plan, separators=(",", ":")), encoding="utf-8")
    print(f"R14: {len(catalogue['cities'])} cities, {len(files)} dated plans, {count} physical reserves")


if __name__ == "__main__":
    main()
