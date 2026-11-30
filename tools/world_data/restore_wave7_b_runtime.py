#!/usr/bin/env python3
"""Restore the published simulation metadata without rendering assets.

Run in a trusted Actions job with GH_TOKEN authorized to read draft releases.
GitHub draft access requires repository push access, even though this script
uses GET only. The token is sent
only to api.github.com; neither it nor object-storage redirect URLs are logged.
ZIP ranges normally transfer just the central directory and selected members.
Servers without byte ranges may download a confirmed asset smaller than 100 MiB.

The R14 catalogue contains all 300 frozen cities. build_city_models.py publishes
each row's reserves directly from that plan's wwo.reserves. The formal simulation
reads only city_id/reserves from these plans, so copying those exact values is
sufficient for construction and military parcels. These metadata-only plans are
not rendering assets. Missing values are recovered from original plan members,
following the documented R3/R6/.../R12-R13/R14 archive chain, never from invented
geometry, capacities, or test fixtures.
"""

from __future__ import annotations

import argparse
import codecs
import io
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import zipfile


REPOSITORY = "ryoumiyahayato/wwo"
MAP_VERSION = "regional-2026-11-14"
MAX_ARCHIVE = 100 * 1024 * 1024
MAX_CATALOGUE = 32 * 1024 * 1024
MAX_PLAN = 128 * 1024 * 1024
MAX_METADATA = 4 * 1024 * 1024
CHUNK = 64 * 1024
REPO_ROOT = Path(__file__).resolve().parents[2]

# Ordered as docs/BUILD_AND_RECOVERY.md, then the R14 release's recovery notes.
# R14 has a complete catalogue; older archives are needed only if a required
# plan's original reserves are absent from that catalogue.
ADMIN_ASSET = (807116017, "global-admin2-1900-political-blocks.zip", 41_446_382)
CITY_ASSETS = (
    (804376939, "issue298-qwg-six-city-r3-runtime.zip", 11_469_857),
    (804835347, "issue297-qwg-r6-runtime-delta.zip", 9_140_949),
    (805186299, "issue297-density-r7-runtime-delta.zip", 971_478),
    (805267689, "issue297-protected-r8-runtime-delta.zip", 131_801),
    (805506108, "issue298-batch7-city-runtime-delta.zip", 74_800_911),
    (805527447, "issue299-batch8-city-runtime-delta.zip", 54_569_521),
    (805548932, "issue300-batch9-city-runtime-delta.zip", 39_204_559),
    (805721484, "city-transport-runtime-r12-r13.zip", 56_942_024),
    (807398517, "world-wonders-city-r14.zip", 20_153_652),
)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def github_error_detail(error, headers):
    """Keep useful API diagnostics without credentials or signed request URLs."""
    try:
        body = error.read(64 * 1024 + 1)
        payload = json.loads(body) if len(body) <= 64 * 1024 else {}
    except (OSError, ValueError):
        payload = {}
    if not isinstance(payload, dict):
        payload = {}
    message = payload.get("message", "")
    if not isinstance(message, str):
        message = ""
    for secret in (os.environ.get("GH_TOKEN", ""), headers.get("Authorization", "")):
        if secret:
            message = message.replace(secret, "[redacted]")
    message = re.sub(r"https?://\S+", "[redacted URL]", message)
    message = re.sub(r"\b(?:gh[pousr]_[A-Za-z0-9_]+|github_pat_[A-Za-z0-9_]+)\b", "[redacted token]", message)
    message = " ".join(message.split())[:500]
    details = [message] if message else []
    documentation = payload.get("documentation_url", "")
    if isinstance(documentation, str):
        parsed = urllib.parse.urlsplit(documentation)
        if parsed.scheme == "https" and parsed.netloc == "docs.github.com":
            path = parsed.path
            token = os.environ.get("GH_TOKEN", "")
            if (not token or token not in path) and re.fullmatch(r"/[A-Za-z0-9_./%~-]*", path):
                # Drop query/fragment components; they are unnecessary here.
                details.append("docs=https://docs.github.com" + path)
    permissions = error.headers.get("X-Accepted-GitHub-Permissions", "")
    if permissions and re.fullmatch(r"[A-Za-z0-9_=;, -]{1,200}", permissions):
        details.append("accepted_permissions=" + permissions)
    return "; ".join(details)


def request(url: str, headers: dict[str, str], *, redirect: bool = True, context: str = "runtime asset"):
    if urllib.parse.urlsplit(url).scheme != "https":
        raise ValueError(f"{context}: request must use HTTPS")
    opener = urllib.request.build_opener() if redirect else urllib.request.build_opener(NoRedirect())
    try:
        return opener.open(urllib.request.Request(url, headers=headers), timeout=90)
    except urllib.error.HTTPError as error:
        if not redirect and error.code in (301, 302, 303, 307, 308):
            return error
        details = github_error_detail(error, headers)
        suffix = ": " + details if details else ""
        raise RuntimeError(f"{context}: HTTP {error.code}{suffix}") from None
    except (urllib.error.URLError, TimeoutError) as error:
        # Exception strings may contain signed URLs. Report only their category.
        raise RuntimeError(f"{context}: request failed ({type(error).__name__})") from None


def read_limited(stream, limit: int) -> bytes:
    content = stream.read(limit + 1)
    if len(content) > limit:
        raise ValueError("runtime metadata exceeds its size limit")
    return content


class RangeZip(io.RawIOBase):
    """Seekable HTTP ranges with a bounded, temporary full-download fallback."""

    def __init__(self, url: str, size: int, record: dict):
        super().__init__()
        self.url, self.size, self.record = url, size, record
        self.position = 0
        self.download = None

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.position

    def seek(self, offset, whence=io.SEEK_SET):
        if whence not in (io.SEEK_SET, io.SEEK_CUR, io.SEEK_END):
            raise ValueError("invalid ZIP seek")
        position = offset + (self.position if whence == io.SEEK_CUR else self.size if whence == io.SEEK_END else 0)
        if position < 0:
            raise ValueError("negative ZIP seek")
        self.position = position
        return position

    def full_download(self, response):
        if not 0 < self.size < MAX_ARCHIVE:
            raise ValueError("server lacks byte ranges and archive exceeds 100 MiB")
        target = tempfile.TemporaryFile()
        try:
            count = 0
            while block := response.read(CHUNK):
                count += len(block)
                if count > self.size:
                    raise ValueError("asset download exceeds the published size")
                target.write(block)
            if count != self.size:
                raise ValueError("asset download differs from the published size")
            self.record["downloaded_bytes"] += count
            self.record["transfer"] = "full_download_range_unavailable"
            self.download = target
        except Exception:
            target.close()
            raise

    def read(self, size=-1):
        length = max(0, self.size - self.position)
        if size >= 0:
            length = min(length, size)
        if not length:
            return b""
        if self.download is None:
            start, end = self.position, self.position + length - 1
            headers = {"User-Agent": "WWO-headless-runtime", "Range": f"bytes={start}-{end}", "Accept-Encoding": "identity"}
            # The object-storage request has no Authorization header.
            with request(self.url, headers, context=f"asset {self.record['asset_id']} ZIP range {start}-{end}") as response:
                self.record["http_requests"] += 1
                if response.status == 200:
                    self.full_download(response)
                elif response.status == 206:
                    expected = f"bytes {start}-{end}/{self.size}"
                    if response.headers.get("Content-Range") != expected:
                        raise ValueError("asset server returned an unexpected byte range")
                    result = read_limited(response, length)
                    if len(result) != length:
                        raise ValueError("truncated asset byte range")
                    self.record["downloaded_bytes"] += length
                    self.position += length
                    return result
                else:
                    raise ValueError("asset server did not return a byte range or a complete asset")
        self.download.seek(self.position)
        result = self.download.read(length)
        self.position += len(result)
        return result

    def close(self):
        if self.download is not None:
            self.download.close()
        super().close()


def open_asset(asset: tuple[int, str, int], token: str, records: list[dict]) -> RangeZip:
    asset_id, name, expected_size = asset
    api = f"https://api.github.com/repos/{REPOSITORY}/releases/assets/{asset_id}"
    headers = {"Authorization": f"Bearer {token}", "User-Agent": "WWO-headless-runtime", "X-GitHub-Api-Version": "2022-11-28"}
    with request(api, {**headers, "Accept": "application/vnd.github+json"}, redirect=False,
                 context=f"asset {asset_id} metadata GET") as response:
        if response.status != 200:
            raise ValueError("GitHub asset metadata unexpectedly redirected")
        metadata = json.loads(read_limited(response, 1024 * 1024))
    if (metadata.get("id"), metadata.get("name"), metadata.get("size"), metadata.get("state")) != (asset_id, name, expected_size, "uploaded"):
        raise ValueError(f"published metadata differs for runtime asset {asset_id}")
    record = {"asset_id": asset_id, "name": name, "archive_bytes": expected_size,
              "downloaded_bytes": 0, "http_requests": 1, "transfer": "http_ranges", "selected_entries": []}
    records.append(record)
    # Handle the authenticated API redirect ourselves so credentials cannot cross hosts.
    with request(api, {**headers, "Accept": "application/octet-stream"}, redirect=False,
                 context=f"asset {asset_id} download redirect GET") as response:
        record["http_requests"] += 1
        if response.status in (301, 302, 303, 307, 308):
            location = response.headers.get("Location", "")
            if urllib.parse.urlsplit(location).scheme != "https":
                raise ValueError("GitHub asset did not return an HTTPS download location")
            return RangeZip(location, expected_size, record)
        if response.status == 200 and response.headers.get_content_type() in ("application/octet-stream", "application/zip"):
            reader = RangeZip("https://api.github.com/", expected_size, record)
            reader.full_download(response)
            return reader
        raise ValueError(f"GitHub did not provide downloadable bytes for runtime asset {asset_id}")


def members(archive: zipfile.ZipFile) -> dict[str, zipfile.ZipInfo]:
    selected = {}
    for info in archive.infolist():
        name = info.filename
        path = PurePosixPath(name)
        if len(name) > 1024 or any(ord(c) < 32 for c in name) or "\\" in name or path.is_absolute() or ".." in path.parts or any(":" in part for part in path.parts):
            raise ValueError("runtime archive contains an unsafe member path")
        if info.is_dir():
            continue
        if name.startswith("data/"):
            name = name[5:]
        if name in selected:
            raise ValueError("runtime archive contains duplicate member paths")
        if (info.external_attr >> 16) & 0o170000 == 0o120000 or info.flag_bits & 1:
            raise ValueError("runtime archive contains a symbolic link or encrypted member")
        selected[name] = info
    return selected


def read_member(archive, info, limit, record):
    if info.file_size > limit:
        raise ValueError(f"runtime member exceeds its size limit: {info.filename}")
    with archive.open(info) as stream:
        content = read_limited(stream, limit)
    # Reading to EOF invokes ZipExtFile's CRC check.
    record["selected_entries"].append(info.filename)
    return content


def plan_metadata(archive, info, record):
    """Keep only leading wwo metadata, then stream to EOF to verify ZIP CRC."""
    if info.file_size > MAX_PLAN:
        raise ValueError("city plan exceeds the formal runtime size limit")
    header = b'{"type":"FeatureCollection","wwo":'
    with archive.open(info) as stream:
        prefix = stream.read(len(header))
        if prefix == header:
            decoder = codecs.getincrementaldecoder("utf-8")()
            text = ""
            for _ in range(MAX_METADATA // CHUNK):
                block = stream.read(CHUNK)
                text += decoder.decode(block, final=not block)
                try:
                    value, _ = json.JSONDecoder().raw_decode(text)
                    break
                except json.JSONDecodeError:
                    if not block:
                        raise ValueError("city plan has incomplete metadata") from None
            else:
                raise ValueError("city plan metadata exceeds 4 MiB")
        else:
            value = json.loads(prefix + read_limited(stream, MAX_PLAN - len(prefix)))["wwo"]
        # Normally all reserves come directly from the complete R14 catalogue.
        # A fallback original plan is consumed fully to check its ZIP CRC; its
        # rendering geometry is neither retained in memory nor installed.
        while stream.read(CHUNK):
            pass
    record["selected_entries"].append(info.filename)
    return value


def safe_plan_name(name):
    if not isinstance(name, str) or not name or len(name) > 240 or PurePosixPath(name).name != name or name in (".", "..") or any(c in name for c in "\\:") or any(ord(c) < 32 for c in name):
        raise ValueError("city catalogue has an unsafe plan filename")
    return name


def validate_reserves(city, value):
    # Match PlanMetadata/Reserve in formal_enterprise/construction.rs exactly.
    # Zero-area and unavailable parcels are valid source records; IndustrialSites
    # decides which positive, unallocated industrial parcels can actually be used.
    if not isinstance(value, dict) or value.get("city_id") != city or not isinstance(value.get("reserves", []), list):
        raise ValueError(f"published city reserve metadata is missing or mismatched: {city}")
    seen = set()
    for reserve in value.get("reserves", []):
        if not isinstance(reserve, dict):
            raise ValueError(f"published reserve is not an object: {city}")
        parcel = reserve.get("parcel_id")
        if not isinstance(parcel, list) or len(parcel) != 2 or any(type(v) is not int or not -(2**31) <= v < 2**31 for v in parcel):
            raise ValueError(f"published parcel ID is invalid: {city}")
        if tuple(parcel) in seen:
            raise ValueError(f"published city has duplicate reserve IDs: {city}")
        seen.add(tuple(parcel))
        capacity = reserve.get("capacity_m2")
        if type(capacity) is not int or not 0 <= capacity < 2**32:
            raise ValueError(f"published parcel capacity is not a u32: {city}, parcel={parcel}, capacity={capacity!r}")
        if not isinstance(reserve.get("availability"), str) or not isinstance(reserve.get("type"), str):
            raise ValueError(f"published parcel classification is missing: {city}")
        point = reserve.get("point")
        if point is not None and (not isinstance(point, list) or len(point) != 2 or any(type(v) not in (int, float) or not math.isfinite(v) for v in point)):
            raise ValueError(f"published optional parcel coordinates are invalid: {city}")


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")


def restore(data: Path, token: str):
    records = []
    roster = REPO_ROOT / "data/world_map/historical/city_landscape_1900/candidates.jsonl"
    required = {row["city_id"] for line in roster.read_text(encoding="utf-8").splitlines() if (row := json.loads(line)).get("construction")}
    if len(required) != 300:
        raise ValueError("the frozen opening roster no longer contains the expected 300 cities")
    data.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".wwo-headless-runtime-", dir=data.parent) as folder:
        stage = Path(folder)
        with open_asset(ADMIN_ASSET, token, records) as reader, zipfile.ZipFile(reader) as archive:
            index = members(archive)
            info = index.get("administrative-blocks/world.json")
            if info is None:
                raise ValueError("published administrative archive has no world.json")
            content = read_member(archive, info, MAX_PLAN, reader.record)
            world = json.loads(content)
            districts = world.get("admin", [])
            ids = [row.get("admin_id") for row in districts]
            if not ids or None in ids or len(set(ids)) != len(ids) or not world.get("admin_state") or not world.get("administrative_places"):
                raise ValueError("published administrative catalogue lacks complete formal identities")
            admin_counts = {"regions": len(ids), "level2": sum(row.get("level") == 2 for row in districts),
                            "named_places": len(world["administrative_places"])}
            target = stage / "maps" / MAP_VERSION / "world.json"
            target.parent.mkdir(parents=True)
            target.write_bytes(content)
            del content, world, districts, ids
            # The delta's global WWORGN1 file holds the actual QWG-masked
            # political block. DistrictRaster reads it directly; no terrain or
            # colour blocks and no base-map recomposition are necessary.
            raster = index.get("administrative-blocks/world.wcm")
            if raster is None:
                raise ValueError("published administrative archive has no global political raster")
            raster_bytes = read_member(archive, raster, MAX_PLAN, reader.record)
            if not raster_bytes.startswith(b"WWORGN1"):
                raise ValueError("published global political raster is not a regional WCM")
            (target.parent / "world.wcm").write_bytes(raster_bytes)
            admin_counts["global_raster_bytes"] = len(raster_bytes)
            del raster_bytes

        plans, missing, origins = {}, {}, {}
        with open_asset(CITY_ASSETS[-1], token, records) as reader, zipfile.ZipFile(reader) as archive:
            index = members(archive)
            info = index.get("city-models/catalogue.json")
            if info is None:
                raise ValueError("published R14 archive has no complete city catalogue")
            content = read_member(archive, info, MAX_CATALOGUE, reader.record)
            catalogue = json.loads(content)
            rows = {}
            for row in catalogue.get("cities", []):
                city = row.get("id")
                if city is None:
                    continue
                if city in rows:
                    raise ValueError("published city catalogue has duplicate identities")
                rows[city] = row
            if not required <= rows.keys():
                raise ValueError("published R14 catalogue does not cover the frozen city roster")
            for city in sorted(required):
                row = rows[city]
                name = safe_plan_name(row.get("plan"))
                if name in plans or name in missing:
                    raise ValueError("published cities share a plan filename")
                if "reserves" in row:
                    value = {"city_id": city, "reserves": row["reserves"]}
                    validate_reserves(city, value)
                    plans[name] = value
                    origins[city] = {"asset_id": CITY_ASSETS[-1][0], "entry": info.filename, "field": f"cities[{city}].reserves"}
                else:
                    missing[name] = city
            recover_plans(archive, index, reader.record, missing, plans, origins)
            target = stage / "city-models" / "catalogue.json"
            target.parent.mkdir(parents=True)
            target.write_bytes(content)

        # Revision-qualified plan filenames are immutable. Resolve missing plans
        # newest first; the complete R14 catalogue remains the installed index.
        for asset in reversed(CITY_ASSETS[:-1]):
            if not missing:
                break
            with open_asset(asset, token, records) as reader, zipfile.ZipFile(reader) as archive:
                recover_plans(archive, members(archive), reader.record, missing, plans, origins)
        if missing:
            raise ValueError(f"published city archives lack {len(missing)} required plans")
        for name, value in plans.items():
            write_json(stage / "city-models" / name, {"wwo": value})
        provenance = {"schema_version": 1, "repository": REPOSITORY, "purpose": "formal headless simulation metadata",
                      "administration": admin_counts, "cities": len(required),
                      "reserve_count": sum(len(v.get("reserves", [])) for v in plans.values()),
                      "usable_reserves": {kind: sum(r.get("type") == kind and r.get("availability") == "unallocated"
                          and r.get("capacity_m2", 0) > 0 for v in plans.values() for r in v.get("reserves", []))
                          for kind in ("reserved_industrial", "reserved_military")},
                      "cities_without_usable_industrial_reserve": sorted(v["city_id"] for v in plans.values()
                          if not any(r.get("type") == "reserved_industrial" and r.get("availability") == "unallocated"
                                     and r.get("capacity_m2", 0) > 0 for r in v.get("reserves", []))),
                      "plan_representation": "Exact published city_id/reserves; rendering geometry is not installed.",
                      "assets": records, "city_sources": origins}
        write_json(stage / "wave7_b_runtime_sources.json", provenance)
        # Publish only after every required identity and parcel was restored.
        for source in sorted(stage.rglob("*")):
            if source.is_file():
                destination = data / source.relative_to(stage)
                destination.parent.mkdir(parents=True, exist_ok=True)
                os.replace(source, destination)
    print(json.dumps({"administration": admin_counts, "cities": len(required),
                      "reserves": provenance["reserve_count"], "assets": len(records),
                      "downloaded_bytes": sum(r["downloaded_bytes"] for r in records),
                      "sources": str(data / "wave7_b_runtime_sources.json")}, ensure_ascii=False))


def recover_plans(archive, index, record, missing, plans, origins):
    for name, city in list(missing.items()):
        info = index.get("city-models/" + name)
        if info is None:
            continue
        value = plan_metadata(archive, info, record)
        validate_reserves(city, value)
        plans[name] = value
        origins[city] = {"asset_id": record["asset_id"], "entry": info.filename, "field": "wwo"}
        del missing[name]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, default=REPO_ROOT / "data", help="headless runtime data directory")
    args = parser.parse_args()
    token = os.environ.get("GH_TOKEN")
    if not token:
        parser.error("GH_TOKEN with access to the repository's draft releases is required")
    try:
        restore(args.data, token)
    except (ValueError, RuntimeError, OSError, KeyError, TypeError, zipfile.BadZipFile) as error:
        # These messages deliberately omit request headers and redirected URLs.
        print(f"Runtime restore failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
