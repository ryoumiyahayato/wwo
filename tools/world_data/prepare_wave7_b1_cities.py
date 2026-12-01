#!/usr/bin/env python3
"""Restore published city parcel metadata for the native Wave 7-B1 baseline.

The official R14 catalogue contains the original city plan reserves. The
headless simulation reads these fields, not WCB pages or rendering geometry.
No administrative data, generated parcels, or changed capacities are installed.
"""
from __future__ import annotations

import argparse
import json
import math
import os
from pathlib import Path
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[2]
ASSET_ID = 807398517
ASSET_NAME = "world-wonders-city-r14.zip"
ASSET_SIZE = 20_153_652
ASSET_URL = f"https://api.github.com/repos/ryoumiyahayato/wwo/releases/assets/{ASSET_ID}"
CATALOGUE = "city-models/catalogue.json"
MAX_CATALOGUE = 32 * 1024 * 1024
MAX_PLAN = 128 * 1024 * 1024
MAX_METADATA = 4 * 1024 * 1024


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def limited_read(response, limit):
    content = response.read(limit + 1)
    if len(content) > limit:
        raise ValueError("published resource exceeds its size limit")
    return content


def download(token, destination):
    """Keep authorization on api.github.com; never print signed asset URLs."""
    opener = urllib.request.build_opener(NoRedirect())
    headers = {"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json",
               "User-Agent": "WWO-wave7-b1-city-metadata",
               "X-GitHub-Api-Version": "2022-11-28"}
    with opener.open(urllib.request.Request(ASSET_URL, headers=headers), timeout=60) as response:
        metadata = json.loads(limited_read(response, 1024 * 1024))
    if (metadata.get("id"), metadata.get("name"), metadata.get("size"), metadata.get("state")) != (
            ASSET_ID, ASSET_NAME, ASSET_SIZE, "uploaded"):
        raise ValueError("official R14 asset identity or length changed")
    headers["Accept"] = "application/octet-stream"
    try:
        response = opener.open(urllib.request.Request(ASSET_URL, headers=headers), timeout=60)
    except urllib.error.HTTPError as error:
        if error.code not in (301, 302, 303, 307, 308):
            raise
        location = error.headers.get("Location", "")
        error.close()
        parsed = urllib.parse.urlsplit(location)
        if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password:
            raise ValueError("official asset redirect is not an HTTPS resource") from None
        # A fresh request contains no GitHub authorization. Further redirects
        # therefore cannot forward the token to storage or another host.
        response = urllib.request.urlopen(urllib.request.Request(
            location, headers={"Accept-Encoding": "identity"}), timeout=90)
    count = 0
    with response, destination.open("wb") as target:
        while block := response.read(min(1024 * 1024, ASSET_SIZE + 1 - count)):
            count += len(block)
            if count > ASSET_SIZE:
                raise ValueError("official R14 asset exceeds its published length")
            target.write(block)
    if count != ASSET_SIZE:
        raise ValueError("official R14 asset has an incomplete body")
    return count


def member(archive, name, limit):
    matches = [info for info in archive.infolist() if info.filename in (name, "data/" + name)]
    if len(matches) != 1 or matches[0].is_dir() or matches[0].flag_bits & 1:
        raise ValueError("published ZIP has a missing, duplicate, or encrypted metadata member")
    if not 0 < matches[0].file_size <= limit:
        raise ValueError("published ZIP metadata member exceeds its size limit")
    return matches[0]


def plan_name(value):
    if not isinstance(value, str) or value in ("", ".", "..") or any(c in value for c in "/\\:\0"):
        raise ValueError("invalid published city plan filename")
    return value


def validate_reserves(city, value):
    if not isinstance(value, dict) or value.get("city_id") != city or not isinstance(value.get("reserves"), list):
        raise ValueError("published plan lacks its city identity or original reserves")
    seen = set()
    for reserve in value["reserves"]:
        if not isinstance(reserve, dict):
            raise ValueError("invalid published reserve")
        parcel = reserve.get("parcel_id")
        capacity = reserve.get("capacity_m2")
        point = reserve.get("point")
        if (not isinstance(parcel, list) or len(parcel) != 2
                or any(type(n) is not int or not -(2**31) <= n < 2**31 for n in parcel)
                or tuple(parcel) in seen or type(capacity) is not int or not 0 <= capacity < 2**32
                or not isinstance(reserve.get("type"), str)
                or not isinstance(reserve.get("availability"), str)
                or point is not None and (not isinstance(point, list) or len(point) != 2
                    or any(type(n) not in (int, float) or not math.isfinite(n) for n in point))):
            raise ValueError("invalid published city reserve fields")
        seen.add(tuple(parcel))
    return {"city_id": city, "reserves": value["reserves"]}


def read_plan(stream):
    """Read the published leading wwo object without retaining plan geometry."""
    prefix = b'{"type":"FeatureCollection","wwo":'
    content = bytearray()
    while len(content) <= MAX_METADATA:
        block = stream.read(min(65536, MAX_METADATA + 1 - len(content)))
        if not block:
            break
        content.extend(block)
        try:
            text = content.decode("utf-8")
            if content.startswith(prefix):
                value, _ = json.JSONDecoder().raw_decode(text[len(prefix):])
                return value
            # Existing metadata-only files use the same native Plan structure.
            value = json.loads(text)
            return value["wwo"]
        except (UnicodeDecodeError, json.JSONDecodeError):
            continue
    raise ValueError("published city plan metadata is missing or exceeds 4 MiB")


def collect(archive, required):
    info = member(archive, CATALOGUE, MAX_CATALOGUE)
    content = archive.read(info)  # ZipFile also checks this member's original CRC.
    catalogue = json.loads(content)
    rows = {}
    for row in catalogue["cities"]:
        city = row.get("id")
        if city is None:
            continue
        if city in rows:
            raise ValueError("duplicate published city identity")
        rows[city] = row
    if not required <= rows.keys():
        raise ValueError("official R14 catalogue does not cover the frozen city roster")
    plans, origins = {}, {}
    for city in sorted(required):
        row = rows[city]
        name = plan_name(row.get("plan"))
        if name.casefold() in {n.casefold() for n in plans}:
            raise ValueError("published cities share a plan filename")
        source = info.filename
        if "reserves" in row:
            value = {"city_id": city, "reserves": row["reserves"]}
        else:
            plan_info = member(archive, "city-models/" + name, MAX_PLAN)
            source = plan_info.filename
            with archive.open(plan_info) as stream:
                value = read_plan(stream)
                while stream.read(65536):  # Complete original ZIP CRC validation.
                    pass
        plans[name] = validate_reserves(city, value)
        origins[city] = {"member": source, "field": "cities[].reserves" if "reserves" in row else "wwo"}
    return content, plans, origins


def install(data, content, plans):
    """Preserve full installed plans and unrelated files; never replace conflicts."""
    target = data / "city-models"
    catalogue = target / "catalogue.json"
    if catalogue.exists() and json.loads(catalogue.read_bytes()) != json.loads(content):
        raise ValueError("installed city catalogue differs; refusing to replace existing resources")
    missing = []
    for name, value in plans.items():
        path = target / name
        if path.exists():
            with path.open("rb") as stream:
                actual = validate_reserves(value["city_id"], read_plan(stream))
            if actual != value:
                raise ValueError("installed city plan differs; refusing to replace existing resources")
        else:
            missing.append((path, value))
    target.mkdir(parents=True, exist_ok=True)
    for path, value in missing:
        path.write_text(json.dumps({"wwo": value}, ensure_ascii=False, allow_nan=False) + "\n", encoding="utf-8")
    if not catalogue.exists():
        catalogue.write_bytes(content)


def prepare(data, output, token):
    roster = ROOT / "data/world_map/historical/city_landscape_1900/candidates.jsonl"
    rows = [json.loads(line) for line in roster.read_text(encoding="utf-8").splitlines()]
    required = {row["city_id"] for row in rows if row.get("construction")}
    if len(required) != 300:
        raise ValueError("the frozen construction roster is no longer the published 300 cities")
    # Only this invocation's bounded archive is removed on exit. Installed city
    # data and other runner resources are never cleaned or replaced.
    with tempfile.TemporaryDirectory(prefix="wwo-wave7-b1-cities-") as folder:
        archive_path = Path(folder) / ASSET_NAME
        downloaded_bytes = download(token, archive_path)
        with zipfile.ZipFile(archive_path) as archive:
            catalogue, plans, origins = collect(archive, required)
    install(data, catalogue, plans)
    reserves = [reserve for plan in plans.values() for reserve in plan["reserves"]]
    report = {"schema_version": 1, "asset_id": ASSET_ID, "asset_name": ASSET_NAME,
              "asset_api_url": ASSET_URL, "downloaded_bytes": downloaded_bytes,
              "city_count": len(plans), "reserve_count": len(reserves),
              "usable_reserves": {kind: sum(r["type"] == kind and r["availability"] == "unallocated"
                                            and r["capacity_m2"] > 0 for r in reserves)
                                  for kind in ("reserved_industrial", "reserved_military")},
              "representation": "Original published city_id/reserves; rendering geometry is not installed.",
              "city_sources": origins}
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: report[key] for key in ("asset_id", "downloaded_bytes", "city_count", "reserve_count", "usable_reserves")}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data-dir", type=Path, default=ROOT / "data")
    parser.add_argument("--output", type=Path, default=ROOT / "local-artifacts/world-data-audit/wave7/wave7_b1_city_resources.json")
    args = parser.parse_args()
    token = os.environ.get("GH_TOKEN")
    if not token:
        parser.error("GH_TOKEN with access to the official draft release is required")
    try:
        prepare(args.data_dir, args.output, token)
    except (OSError, ValueError, KeyError, TypeError, zipfile.BadZipFile) as error:
        # urllib exceptions may contain a signed URL; only status/category is safe.
        detail = f"HTTP {error.code}" if isinstance(error, urllib.error.HTTPError) else type(error).__name__
        if isinstance(error, ValueError):
            detail = str(error)
        print(f"City metadata preparation failed: {detail}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
