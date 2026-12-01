#!/usr/bin/env python3
"""Audit Wave 8-B1 Chinese display data, without changing runtime code or data.

Core records and their ID-scoped translation table must agree. Original names
used by machine IDs and source citations are not display translation failures.
The large administrative gazetteers form a separate, non-blocking name tier;
their small, reusable administrative type labels still belong to the core tier.

    python3 tools/audit_wave8_zh_cleanliness.py --strict
    python3 tools/audit_wave8_zh_cleanliness.py --strict --json

This checks coverage and consistency, not the historical accuracy of a newly
invented translation. Translations require human review of the identified entity.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import sys
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
HISTORICAL = "data/world_map/historical/"
DISPLAY_NAMES = HISTORICAL + "display_names_zh.json"
TRANSPORT = "data/alpha/historical_transport_network_1900/transport_compact.json"
OFFICES = "rust/strategic-host/src/formal_organization_registration/historical_offices.rs"

# Floors are independent of the translation table. Deleting a source collection
# and its translations together must never manufacture 100% coverage.
MINIMUM_RECORDS = {
    "political_units": 151, "capitals": 151, "admin1": 167,
    "historical_admin1": 327, "ports": 51, "shipping_routes": 64,
    "people": 159, "enterprises": 72, "civic_organizations": 206,
    "commodities": 67, "recipes": 48, "technologies": 109, "events": 300,
    "transport_gateways": 138, "maritime_corridors": 58,
    "river_corridors": 13, "river_hubs": 46,
}

# (path, Rust declaration, kind, serialized key convention). These declarations
# are read only: 8-B1 does not rewrite or compile any Rust source.
RUST = "rust/strategic-host/src/"
ENUM_SOURCES = {
    "ideologies": (RUST + "formal_bootstrap/ideology.rs", "Ideology", "enum", "snake"),
    "treaties": (RUST + "formal_organization_diplomacy.rs", "TreatyKind", "enum", "snake"),
    "diplomatic_actions": (RUST + "formal_organization_diplomacy.rs", "DiplomaticAction", "enum", "snake"),
    "conflicts": (RUST + "formal_organization_diplomacy.rs", "Conflict", "enum", "snake"),
    "opening_ties": (RUST + "formal_organization_diplomacy.rs", "OpeningTie", "enum", "snake"),
    "crisis_kinds": (RUST + "formal_dynamic_crises.rs", "CrisisKind", "enum", "verbatim"),
    "crisis_decisions": (RUST + "formal_dynamic_crises.rs", "Decision", "enum", "verbatim"),
    "organization_kinds": (RUST + "formal_organization_registration.rs", "OrganizationKind", "enum", "verbatim"),
    "organization_roles": (RUST + "formal_organization_registration.rs", "OrganizationRole", "enum", "verbatim"),
    "civic_legality": (RUST + "formal_organization_registration/civic.rs", "CivicLegality", "enum", "snake"),
    "civic_career_tracks": (RUST + "formal_organization_registration/civic.rs", "CivicCareerTrack", "enum", "snake"),
    "unit_types": (RUST + "formal_army/composition.rs", "ArmyComposition", "struct", "verbatim"),
    "ship_types": (RUST + "formal_navy.rs", "ShipComposition", "struct", "verbatim"),
    "building_types": (RUST + "map_facilities.rs", "Facility", "enum", "snake"),
    "building_states": (RUST + "battlefield_terrain.rs", "BuildingState", "enum", "verbatim"),
    "construction_kinds": (RUST + "formal_enterprise/construction.rs", "ConstructionKind", "enum", "snake"),
    "construction_phases": (RUST + "formal_enterprise/construction.rs", "ConstructionPhase", "enum", "snake"),
    "technology_categories": (RUST + "formal_tech.rs", "Category", "enum", "snake"),
    "technology_modifiers": (RUST + "formal_tech.rs", "Modifier", "enum", "snake"),
    "army_supply": (RUST + "formal_army.rs", "ArmySupply", "enum", "verbatim"),
    "naval_stations": (RUST + "formal_navy.rs", "NavalStation", "enum", "snake"),
    "sea_control": (RUST + "formal_navy.rs", "SeaControl", "enum", "verbatim"),
    "landing_targets": (RUST + "formal_navy/landing.rs", "LandingTarget", "enum", "snake"),
    "landing_statuses": (RUST + "formal_navy/landing.rs", "LandingStatus", "enum", "verbatim"),
    "political_organization_kinds": (RUST + "formal_organization_registration/territory.rs", "PoliticalOrganizationKind", "enum", "snake"),
    "crisis_scopes": (RUST + "formal_dynamic_crises.rs", "Scope", "enum", "verbatim"),
    "ideology_match_levels": (RUST + "formal_bootstrap/ideology.rs", "MatchLevel", "enum", "verbatim"),
    "authority_kinds": (RUST + "formal_bootstrap.rs", "AuthorityKind", "enum", "verbatim"),
}

# These categorical display values are stored as strings, rather than Rust
# enums. Read their actual source rosters so a new ideology or political status
# cannot silently escape translation coverage.
DATA_ENUM_SOURCES = {
    "civic_ideologies": (HISTORICAL + "civic_organizations_1900.json", "organizations", "ideology_tag"),
    "civic_entity_forms": (HISTORICAL + "civic_organizations_1900.json", "organizations", "entity_form"),
    "polity_statuses": (HISTORICAL + "political_units_1900.json", "units", "status"),
    "polity_relationships": (HISTORICAL + "political_units_1900.json", "units", "relationship"),
}

LONG_TAIL_FILES = {
    "france_lower": HISTORICAL + "france_lower_1900_identity.json",
    "russian_empire": HISTORICAL + "russian_empire_1897_identity.json",
    "britain_counties": HISTORICAL + "britain_historic_counties_identity.json",
    "german_administration": HISTORICAL + "german_administration_1900_identity.json",
}
TYPE_LABELS = ("unit_type_name_zh", "authority_type_name_zh")

# These are provenance, not player-facing entity names. The exemption is based
# on a field's role, never on arbitrary English words or a whole input file.
SOURCE_FIELDS = frozenset({
    "source", "sources", "source_groups", "source_registry", "source_name",
    "source_name_zh", "source_title", "source_basis", "source_citation",
    "source_license", "source_id", "source_ids", "source_url", "source_urls",
    "historical_source_name", "location_source_name", "original_name",
    "attribution", "publisher", "author", "license", "license_url",
    "locator", "supporting_locators", "citation", "citations", "references",
})
DISPLAY_FIELDS = frozenset({
    "name", "names", "short_name", "title", "titles", "label", "labels",
    "description", "descriptions", "background", "region", "organization_name",
    "site_name", "opening_note", "unit_name", "history",
})


def chinese_text(value):
    """Require actual Chinese text, not '中文 English' or an empty placeholder.

    X射线 and T型车 are conventional scientific/model designations. Only those
    exact contexts exempt X/T; an arbitrary English name is never whitelisted.
    """
    if not isinstance(value, str) or not value.strip():
        return False
    text = value.strip()
    text = re.sub(r"(?<![A-Za-z])X(?=\s*射线)", "", text)
    text = re.sub(r"(?<![A-Za-z])T(?=\s*型车)", "", text)
    han = False
    for char in text:
        code = ord(char)
        is_han = (0x3400 <= code <= 0x9FFF or 0xF900 <= code <= 0xFAFF
                  or 0x20000 <= code <= 0x2FA1F)
        han |= is_han
        if unicodedata.category(char).startswith("L") and not is_han:
            return False
    return han and text not in {"未翻译", "待翻译", "待译", "未知", "待补充"}


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key: " + key)
        result[key] = value
    return result


def localized_value(row, preferred, *fallbacks):
    """Select one display value, matching a nonempty localized-name fallback.

    Do not count the preserved English fallback as another missing translation.
    An explicitly nonempty bad translation cannot fall through to a good name.
    """
    if not isinstance(row, dict):
        return None, preferred
    for key in (preferred, *fallbacks):
        value = row.get(key)
        if value is not None and value != "" and value != []:
            if isinstance(value, str) and not value.strip():
                continue
            return value, key
    return None, preferred


def rust_body(text, kind, name):
    """Read a small named declaration; fail closed if its shape stops matching."""
    clean = re.sub(r"/\*.*?\*/|//[^\n]*", "", text, flags=re.S)
    match = re.search(r"\b" + kind + r"\s+" + re.escape(name) + r"\s*\{", clean)
    if not match:
        raise ValueError(f"cannot find Rust {kind} {name}")
    start, depth = match.end(), 1
    for index in range(start, len(clean)):
        if clean[index] == "{":
            depth += 1
        elif clean[index] == "}":
            depth -= 1
            if depth == 0:
                return clean[start:index]
    raise ValueError(f"unterminated Rust {kind} {name}")


def rust_keys(text, declaration, kind, convention):
    body = rust_body(text, kind, declaration)
    if kind == "struct":
        names = re.findall(r"\bpub\s+([a-z][a-z0-9_]*)\s*:", body)
    else:
        body = re.sub(r"#\[[^\]]*\]", "", body)
        parts, depth, start = [], 0, 0
        for index, char in enumerate(body):
            if char in "{([":
                depth += 1
            elif char in "})]":
                depth -= 1
            elif char == "," and depth == 0:
                parts.append(body[start:index])
                start = index + 1
        parts.append(body[start:])
        names = []
        for part in parts:
            if part.strip():
                match = re.match(r"\s*([A-Z][A-Za-z0-9_]*)\b", part)
                if not match:
                    raise ValueError(f"cannot parse variant of {declaration}: {part.strip()!r}")
                names.append(match[1])
    if not names or len(set(names)) != len(names):
        raise ValueError(f"empty or duplicate members in {declaration}")
    if convention == "snake":
        return [re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower() for name in names]
    return names


class Auditor:
    def __init__(self, root):
        self.root = Path(root)
        self.errors = []
        self.warnings = []
        self.groups = {}
        self.tail = {}
        self.documents = {}
        self.texts = {}
        self.handled = set()
        self.entity_ids = {}
        self.display_fields = {"total": 0, "translated": 0}
        self.type_labels = {"total": 0, "translated": 0}
        self.source_metadata_skipped = 0
        self.table = {}
        self.entities = {}

    def error(self, file, path, message):
        issue = {"file": file, "path": path, "message": message}
        if issue not in self.errors:
            self.errors.append(issue)

    def load(self, file, required=True):
        if file in self.documents:
            return self.documents[file]
        try:
            value = json.loads((self.root / file).read_text(encoding="utf-8"),
                               object_pairs_hook=unique_object)
            if not isinstance(value, dict):
                raise ValueError("top-level JSON must be an object")
        except (OSError, UnicodeError, ValueError) as exc:
            if required:
                self.error(file, "$", f"required input unavailable or invalid: {exc}")
            else:
                self.warnings.append(f"{file}: long-tail input unavailable or invalid: {exc}")
            value = {}
        self.documents[file] = value
        return value

    def source_text(self, file):
        if file not in self.texts:
            try:
                self.texts[file] = (self.root / file).read_text(encoding="utf-8")
            except (OSError, UnicodeError) as exc:
                self.error(file, "$", f"required runtime declaration unavailable: {exc}")
                self.texts[file] = ""
        return self.texts[file]

    def collection(self, file, key, dictionary=False):
        doc = self.load(file)
        value = doc.get(key)
        expected = dict if dictionary else list
        if not isinstance(value, expected):
            self.error(file, key, f"required collection must be a {expected.__name__}")
            return {} if dictionary else []
        return value

    def display(self, value, file, path, counter=None):
        counter = self.display_fields if counter is None else counter
        if isinstance(value, list):
            if not value:
                counter["total"] += 1
                self.error(file, path, "display array is empty")
                return False
            valid = True
            for index, item in enumerate(value):
                valid = self.display(item, file, f"{path}[{index}]", counter) and valid
            return valid
        counter["total"] += 1
        if chinese_text(value):
            counter["translated"] += 1
            return True
        self.error(file, path, f"missing Chinese display text or untranslated text: {value!r}")
        return False

    def entity(self, group, identity, fields, file, path):
        """fields: {table_field: (source_object, primary, fallback..., source_path)}."""
        counter = self.groups.setdefault(group, {"total": 0, "translated": 0})
        counter["total"] += 1
        ids = self.entity_ids.setdefault(group, set())
        valid = True
        if not isinstance(identity, str) or not identity:
            self.error(file, path, "record has no stable entity ID")
            identity = f"<missing:{path}>"
            valid = False
        if identity in ids:
            self.error(file, path, f"duplicate {group} ID: {identity}")
            valid = False
        ids.add(identity)
        entries = self.entities.get(group, {})
        entry = entries.get(identity) if isinstance(entries, dict) else None
        if not isinstance(entry, dict):
            self.error(DISPLAY_NAMES, f"entities.{group}.{identity}", "missing entity translation entry")
            entry = {}
            valid = False
        for target, spec in fields.items():
            row, *names, where = spec
            value, selected = localized_value(row, *names)
            for name in names:
                self.handled.add((file, where + "." + name))
            valid = self.display(value, file, where + "." + selected) and valid
            table_value = entry.get(target)
            self.handled.add((DISPLAY_NAMES, f"entities.{group}.{identity}.{target}"))
            if not chinese_text(table_value):
                self.error(DISPLAY_NAMES, f"entities.{group}.{identity}.{target}",
                           "missing or non-Chinese table display text")
                valid = False
            elif table_value != value:
                self.error(DISPLAY_NAMES, f"entities.{group}.{identity}.{target}",
                           f"translation differs from the source display value {value!r}")
                valid = False
        if valid:
            counter["translated"] += 1

    def simple(self, group, file, collection, id_key, mappings, dictionary=False):
        records = self.collection(file, collection, dictionary)
        iterable = records.items() if dictionary else enumerate(records)
        for index, row in iterable:
            path = f"{collection}.{index}" if dictionary else f"{collection}[{index}]"
            if not isinstance(row, dict):
                self.error(file, path, "entity record must be an object")
                continue
            identity = str(index) if dictionary else row.get(id_key)
            fields = {target: (row, *names, path) for target, names in mappings.items()}
            self.entity(group, identity, fields, file, path)

    def scoped_identity(self, scope, original, file, path):
        if (not isinstance(scope, str) or not scope.strip()
                or not isinstance(original, str) or not original.strip()):
            self.error(file, path, "scoped translation requires both an entity/corridor ID and an original name")
            return None
        return scope + "::" + original

    def transport(self):
        """Keep compact machine rows immutable; check aligned display arrays."""
        doc = self.load(TRANSPORT)

        def rows(kind, required):
            fields, values = doc.get(kind + "_field_order"), doc.get(kind + "_rows")
            if (not isinstance(fields, list) or not all(isinstance(x, str) for x in fields)
                    or len(set(fields)) != len(fields) or not set(required) <= set(fields)
                    or not isinstance(values, list)):
                self.error(TRANSPORT, kind, "missing or invalid compact table fields/rows")
                return []
            result = []
            for index, value in enumerate(values):
                if not isinstance(value, list) or len(value) != len(fields):
                    self.error(TRANSPORT, f"{kind}_rows[{index}]", "compact row does not match its field order")
                    result.append({})
                else:
                    result.append(dict(zip(fields, value)))
            return result

        def parallel(key, length):
            values = doc.get(key)
            self.handled.add((TRANSPORT, key))
            if not isinstance(values, list) or len(values) != length:
                self.error(TRANSPORT, key, "display array must align with every original table row")
                return [None] * length
            return values

        def name(group, identity, value, where):
            self.entity(group, identity, {"name_zh": ({"name_zh": value}, "name_zh", where)},
                        TRANSPORT, where)

        domestic = rows("domestic", ("entity_id", "gateway_ports"))
        labels = parallel("domestic_gateway_names_zh", len(domestic))
        for index, row in enumerate(domestic):
            originals = row.get("gateway_ports")
            where = f"domestic_gateway_names_zh[{index}]"
            if not isinstance(originals, list) or not all(isinstance(x, str) and x for x in originals):
                self.error(TRANSPORT, f"domestic_rows[{index}]", "gateway ports must be a string array")
                continue
            translated = labels[index]
            if not isinstance(translated, list) or len(translated) != len(originals):
                self.error(TRANSPORT, where, "gateway display array must align with original ports")
                translated = [None] * len(originals)
            for item_index, original in enumerate(originals):
                identity = self.scoped_identity(row.get("entity_id"), original, TRANSPORT,
                                                f"domestic_rows[{index}].gateway_ports[{item_index}]")
                name("transport_gateways", identity, translated[item_index], f"{where}[{item_index}]")

        maritime = rows("maritime", ("corridor_id", "origin_port", "destination_port"))
        labels = parallel("maritime_names_zh", len(maritime))
        for index, row in enumerate(maritime):
            name("maritime_corridors", row.get("corridor_id"), labels[index], f"maritime_names_zh[{index}]")

        rivers = rows("river", ("corridor_id", "hubs"))
        labels = parallel("river_names_zh", len(rivers))
        hubs = parallel("river_hub_names_zh", len(rivers))
        for index, row in enumerate(rivers):
            name("river_corridors", row.get("corridor_id"), labels[index], f"river_names_zh[{index}]")
            originals = row.get("hubs")
            where = f"river_hub_names_zh[{index}]"
            if not isinstance(originals, list) or not all(isinstance(x, str) and x for x in originals):
                self.error(TRANSPORT, f"river_rows[{index}]", "river hubs must be a string array")
                continue
            translated = hubs[index]
            if not isinstance(translated, list) or len(translated) != len(originals):
                self.error(TRANSPORT, where, "river hub display array must align with original hubs")
                translated = [None] * len(originals)
            for item_index, original in enumerate(originals):
                identity = self.scoped_identity(row.get("corridor_id"), original, TRANSPORT,
                                                f"river_rows[{index}].hubs[{item_index}]")
                name("river_hubs", identity, translated[item_index], f"{where}[{item_index}]")

    def core(self):
        self.table = self.load(DISPLAY_NAMES)
        if self.table.get("schema_version") != 1:
            self.error(DISPLAY_NAMES, "schema_version", "expected schema_version 1")
        self.entities = self.table.get("entities", {})
        if not isinstance(self.entities, dict):
            self.error(DISPLAY_NAMES, "entities", "entities must be an object")
            self.entities = {}

        file = HISTORICAL + "political_units_1900.json"
        for index, row in enumerate(self.collection(file, "units")):
            path = f"units[{index}]"
            if not isinstance(row, dict):
                self.error(file, path, "political unit must be an object")
                continue
            self.entity("political_units", row.get("id"), {
                "name_zh": (row, "name_zh", "name", path),
                "short_name_zh": (row, "short_name_zh", "name_zh", "name", path),
            }, file, path)
            self.entity("capitals", row.get("id"), {
                "name_zh": (row.get("capital"), "name_zh", "name", path + ".capital")
            }, file, path + ".capital")

        self.simple("admin1", HISTORICAL + "global_admin2_1900.json", "regions", "id",
                    {"name_zh": ("name_zh", "name")})
        file = HISTORICAL + "historical_admin1_1900.json"
        for index, country in enumerate(self.collection(file, "countries")):
            path = f"countries[{index}]"
            if not isinstance(country, dict) or not isinstance(country.get("units"), list):
                self.error(file, path, "country must contain a units array")
                continue
            originals = country["units"]
            translated = country.get("units_zh", originals)
            if not isinstance(translated, list) or len(translated) != len(originals):
                self.error(file, path + ".units_zh", "display array must align with the original units")
                translated = [None] * len(originals)
            self.handled.add((file, path + ".units_zh"))
            for item_index, original in enumerate(originals):
                unit_path = f"{path}.units[{item_index}]"
                identity = self.scoped_identity(country.get("entity_id"), original, file, unit_path)
                row = {"name_zh": translated[item_index]}
                self.entity("historical_admin1", identity,
                            {"name_zh": (row, "name_zh", unit_path)}, file, unit_path)

        self.simple("ports", "data/world_map/ports.json", "ports", "id",
                    {"name_zh": ("name_zh", "name")})
        self.simple("shipping_routes", "data/world_map/shipping_routes.json", "routes", "id",
                    {"name_zh": ("name_zh", "name")})
        file = HISTORICAL + "government_offices_1900.json"
        for gi, government in enumerate(self.collection(file, "governments")):
            path = f"governments[{gi}]"
            if not isinstance(government, dict) or not isinstance(government.get("members"), list):
                self.error(file, path, "government must contain a members array")
                continue
            for mi, row in enumerate(government["members"]):
                where = f"{path}.members[{mi}]"
                if not isinstance(row, dict):
                    self.error(file, where, "officeholder must be an object")
                    continue
                self.entity("people", row.get("person"), {
                    "name_zh": (row, "name_zh", "name", where),
                    "title_zh": (row, "title_zh", "title", where),
                }, file, where)
        text = self.source_text(OFFICES)
        match = re.search(r"\bconst\s+OPENING_OFFICES\b.*?=\s*&\[(.*?)\n\];", text, re.S)
        if not match:
            self.error(OFFICES, "OPENING_OFFICES", "cannot read embedded historical officeholders")
        else:
            blocks = re.findall(r"OpeningOffice\s*\{(.*?)\n\s*\}", match[1], re.S)
            if len(blocks) < 3:
                self.error(OFFICES, "OPENING_OFFICES", "embedded officeholder roster is incomplete")
            for index, block in enumerate(blocks):
                row = dict(re.findall(r'\b(person|name|title):\s*"([^"\n]+)"', block))
                path = f"OPENING_OFFICES[{index}]"
                self.entity("people", row.get("person"), {
                    "name_zh": (row, "name_zh", "name", path),
                    "title_zh": (row, "title_zh", "title", path),
                }, OFFICES, path)

        self.simple("enterprises", HISTORICAL + "industrial_enterprises_1900.json", "sites", "key",
                    {"name_zh": ("name_zh", "name"), "site_name_zh": ("site_name_zh", "site_name")})
        file = HISTORICAL + "civic_organizations_1900.json"
        for index, row in enumerate(self.collection(file, "organizations")):
            path = f"organizations[{index}]"
            if not isinstance(row, dict):
                self.error(file, path, "organization must be an object")
                continue
            self.entity("civic_organizations", row.get("id"), {
                "name_zh": (row, "name_zh", "name", path),
                "location_name_zh": (row.get("location"), "name_zh", "name", path + ".location"),
            }, file, path)
        file = "data/alpha/commodity_market_1900.json"
        self.simple("commodities", file, "commodities", "commodity_id",
                    {"name_zh": ("name_zh", "name")})
        self.simple("recipes", file, "recipes", "recipe_id", {"name_zh": ("name_zh", "name")})
        self.simple("technologies", HISTORICAL + "tech_tree_1900.json", "technologies", None,
                    {"name_zh": ("name_zh", "name")}, dictionary=True)
        self.simple("events", HISTORICAL + "events_1900.json", "events", "id",
                    {"title_zh": ("title_zh", "title")})
        self.transport()

        for group, floor in MINIMUM_RECORDS.items():
            counter = self.groups.setdefault(group, {"total": 0, "translated": 0})
            if counter["total"] < floor:
                self.error(DISPLAY_NAMES, f"entities.{group}",
                           f"source roster has {counter['total']} records; required baseline is at least {floor}")
            entries = self.entities.get(group)
            if not isinstance(entries, dict):
                self.error(DISPLAY_NAMES, f"entities.{group}", "required entity category is missing or invalid")
            else:
                for extra in sorted(set(entries) - self.entity_ids.get(group, set())):
                    self.error(DISPLAY_NAMES, f"entities.{group}.{extra}", "translation has no source entity")
        for extra in sorted(set(self.entities) - set(MINIMUM_RECORDS)):
            self.error(DISPLAY_NAMES, f"entities.{extra}", "unknown entity category has no audited source")

    def enums(self):
        domains = self.table.get("enums")
        if not isinstance(domains, dict):
            self.error(DISPLAY_NAMES, "enums", "required enum translation domains are missing")
            domains = {}
        expected_domains = {}
        for domain, (file, declaration, kind, convention) in ENUM_SOURCES.items():
            try:
                expected_domains[domain] = rust_keys(self.source_text(file), declaration, kind, convention)
            except ValueError as exc:
                self.error(file, declaration, str(exc))
                expected_domains[domain] = []
        for domain, (file, collection, field) in DATA_ENUM_SOURCES.items():
            expected = set()
            for index, row in enumerate(self.collection(file, collection)):
                value = row.get(field) if isinstance(row, dict) else None
                if not isinstance(value, str) or not value.strip() or value != value.strip():
                    self.error(file, f"{collection}[{index}].{field}",
                               "categorical display key must be a nonempty string without surrounding whitespace")
                else:
                    expected.add(value)
            expected_domains[domain] = sorted(expected)
        for domain, expected in expected_domains.items():
            entries = domains.get(domain)
            counter = self.groups.setdefault("enum:" + domain, {"total": len(expected), "translated": 0})
            if not isinstance(entries, dict):
                self.error(DISPLAY_NAMES, "enums." + domain, "required enum domain is missing or invalid")
                entries = {}
            for key in expected:
                value = entries.get(key)
                where = f"enums.{domain}.{key}"
                if not isinstance(value, str):
                    self.display_fields["total"] += 1
                    self.error(DISPLAY_NAMES, where, "enum display label must be a Chinese string")
                elif self.display(value, DISPLAY_NAMES, where):
                    counter["translated"] += 1
            for extra in sorted(set(entries) - set(expected)):
                self.error(DISPLAY_NAMES, f"enums.{domain}.{extra}", "enum label has no source member")
        common_ideologies, civic_ideologies = domains.get("ideologies"), domains.get("civic_ideologies")
        if isinstance(common_ideologies, dict) and isinstance(civic_ideologies, dict):
            for key in sorted(set(common_ideologies) & set(civic_ideologies)):
                if common_ideologies[key] != civic_ideologies[key]:
                    self.error(DISPLAY_NAMES, f"enums.civic_ideologies.{key}",
                               "shared ideology must use the same Chinese label as enums.ideologies")
        for extra in sorted(set(domains) - set(expected_domains)):
            self.error(DISPLAY_NAMES, "enums." + extra, "unknown enum domain has no audited source")

    def scan_display(self, value, file, path=""):
        if isinstance(value, dict):
            handled = set()
            for key, item in value.items():
                if key in handled:
                    continue
                where = f"{path}.{key}" if path else key
                if key in SOURCE_FIELDS:
                    self.source_metadata_skipped += 1
                    continue
                if (key == "history" and file == HISTORICAL + "tech_tree_1900.json"
                        and path.startswith("technologies.")
                        and isinstance(value.get("source"), str) and value["source"].strip()):
                    # The technology schema uses this one field for the
                    # historical evidence claim paired with its source URL.
                    self.source_metadata_skipped += 1
                    continue
                if (file, where) in self.handled:
                    continue
                base = key[:-3] if key.endswith("_zh") else key
                if base in DISPLAY_FIELDS or key.endswith("_zh"):
                    localized, selected = localized_value(value, base + "_zh", base)
                    handled.update((base, base + "_zh"))
                    selected_path = f"{path}.{selected}" if path else selected
                    if selected == base + "_zh" and isinstance(value.get(base), list):
                        self.display_array_alignment(value[base], localized, file, selected_path)
                    self.display(localized, file, selected_path)
                else:
                    self.scan_display(item, file, where)
        elif isinstance(value, list):
            for index, item in enumerate(value):
                self.scan_display(item, file, f"{path}[{index}]")

    def display_array_alignment(self, originals, translated, file, path):
        """A short localized array must not hide untranslated original entries.

        Check structure separately from text so a valid translated fallback is
        still counted once. Original-language array members are never treated
        as additional display failures when the arrays align.
        """
        if not isinstance(translated, list) or len(translated) != len(originals):
            self.error(file, path, "display array must align with every original array entry")
            return
        for index, original in enumerate(originals):
            if isinstance(original, list):
                self.display_array_alignment(original, translated[index], file, f"{path}[{index}]")

    def long_tail_file(self, group, file):
        doc = self.load(file, required=False)
        rows = doc.get("units")
        if not isinstance(rows, list):
            self.warnings.append(f"{file}: long-tail units array is missing or invalid")
            return
        counter = self.tail.setdefault(group, {"total": 0, "translated": 0, "original_names": 0})
        for index, row in enumerate(rows):
            if not isinstance(row, dict):
                self.warnings.append(f"{file}: units[{index}] is not an object")
                continue
            counter["total"] += 1
            name, _ = localized_value(row, "name_zh", "historical_name", "name")
            if chinese_text(name):
                counter["translated"] += 1
            else:
                counter["original_names"] += 1
            for key in TYPE_LABELS:
                # The mandatory type is present in every canonical gazetteer;
                # the authority description is optional for some record kinds.
                if key == "unit_type_name_zh" or key in row:
                    self.display(row.get(key), file, f"units[{index}].{key}", self.type_labels)

    def long_tail(self):
        for group, file in LONG_TAIL_FILES.items():
            self.long_tail_file(group, file)
        directory = self.root / HISTORICAL / "france_communes_1900"
        files = sorted(directory.glob("*.json"))
        if not files:
            self.warnings.append(str(directory.relative_to(self.root)) + ": no long-tail files found")
        for path in files:
            self.long_tail_file("france_communes", path.relative_to(self.root).as_posix())

    def run(self):
        self.core()
        self.enums()
        # Only the fixed core inputs are scanned. Do not recursively classify
        # citations, cached geometry or archival source files as entity labels.
        for file, doc in list(self.documents.items()):
            self.scan_display(doc, file)
        self.long_tail()
        total = sum(value["total"] for value in self.groups.values())
        translated = sum(value["translated"] for value in self.groups.values())
        return {
            "schema_version": 1,
            "core": {"groups": self.groups, "total": total, "translated": translated,
                     "display_fields": self.display_fields,
                     "administrative_type_labels": self.type_labels},
            "long_tail": {"blocking": False, "groups": self.tail,
                          "total": sum(value["total"] for value in self.tail.values()),
                          "translated": sum(value["translated"] for value in self.tail.values()),
                          "original_names": sum(value["original_names"] for value in self.tail.values())},
            "source_metadata_fields_excluded": self.source_metadata_skipped,
            "errors": self.errors, "warnings": self.warnings,
        }


def audit(root=ROOT):
    return Auditor(root).run()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true", help="fail on any missing or inconsistent core display data")
    parser.add_argument("--json", action="store_true", help="print the complete machine-readable report")
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root (default: this script's repository)")
    args = parser.parse_args(argv)
    report = audit(args.root)
    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        print("Wave 8-B1 Chinese display data audit")
        print("Core category                         Chinese / total")
        for group, counts in report["core"]["groups"].items():
            print(f"{group:38} {counts['translated']:6} / {counts['total']}")
        labels = report["core"]["administrative_type_labels"]
        print(f"Administrative type labels             {labels['translated']:6} / {labels['total']}")
        print("Long-tail names (not strict blockers)")
        for group, counts in report["long_tail"]["groups"].items():
            print(f"{group:38} {counts['translated']:6} / {counts['total']}  original={counts['original_names']}")
        print(f"Core errors: {len(report['errors'])}; long-tail/source warnings: {len(report['warnings'])}")
        for issue in report["errors"][:30]:
            print(f"ERROR {issue['file']}:{issue['path']}: {issue['message']}")
        if len(report["errors"]) > 30:
            print("Use --json to inspect all errors.")
        for warning in report["warnings"][:10]:
            print("WARNING " + warning)
    return int(args.strict and bool(report["errors"]))


if __name__ == "__main__":
    sys.exit(main())
