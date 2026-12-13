"""Shared, offline checks for the historical index and immutable Wave 1-B prefix."""
from hashlib import sha256
import json
from urllib.parse import urlsplit


BASE_COUNT = 300
# Canonical JSON of events_1900.json at 38ff2cda, including simulation_basis.
BASE_SHA256 = "5600918f0366c508e1d530c189bc8cd342d46a8f76e8443b6e61d5c3b019573c"


def check_originals(doc):
    prefix = {**doc, "events": doc["events"][:BASE_COUNT]}
    body = json.dumps(prefix, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    if sha256(body.encode()).hexdigest() != BASE_SHA256:
        raise ValueError("Wave 1-B: changed or missing original 300 events or simulation basis")


def checked_links(data, events, polities):
    """Only index known IDs; links cannot supply conditions, actions or triggers."""
    if not isinstance(data, dict) or data.keys() != {"scope", "links"}:
        raise ValueError("expected scope and links")
    if not isinstance(data["scope"], str) or not data["scope"].strip() or not isinstance(data["links"], list):
        raise ValueError("invalid historical index")
    result = {}
    for row in data["links"]:
        if not isinstance(row, dict) or row.keys() - {"event_id", "polity_ids", "basis", "supporting_url"}:
            raise ValueError("invalid context fields")
        eid, ids = row.get("event_id"), row.get("polity_ids")
        if not isinstance(eid, str) or eid not in events:
            raise ValueError(f"unknown context event: {eid}")
        if eid in result:
            raise ValueError(f"duplicate context event: {eid}")
        if not isinstance(ids, list) or not ids:
            raise ValueError(f"missing context polities: {eid}")
        for key in ids:
            if not isinstance(key, str) or key not in polities:
                raise ValueError(f"unknown context polity: {eid}/{key}")
        if len(set(ids)) != len(ids):
            raise ValueError(f"duplicate context polity: {eid}")
        if "basis" in row and (not isinstance(row["basis"], str) or not row["basis"].strip()):
            raise ValueError(f"empty context rationale: {eid}")
        if "supporting_url" in row:
            url = row["supporting_url"]
            if not isinstance(url, str) or not url.startswith("https://") or not urlsplit(url).hostname:
                raise ValueError(f"invalid context source: {eid}")
        result[eid] = ids
    return result
