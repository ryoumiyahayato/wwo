"""Apply attested Chinese names by GeoNames ID or Natural Earth admin-1 code.

Inputs: GeoNames alternateNamesV2.zip and cities500.zip (CC BY 4.0),
Natural Earth v5.1.2 admin-1 (public domain), optionally Wikidata P1566
labels in TSV (CC0). OpenCC normalizes traditional spellings for display.
Native names, geometry, admin keys and historical source names are retained.
"""
import argparse
from collections import defaultdict
import csv
from io import TextIOWrapper
import json
from math import cos, hypot, radians
from pathlib import Path
import re
import unicodedata
from zipfile import ZipFile
from opencc import OpenCC

ROOT = Path(__file__).resolve().parents[2]
WORLD = ROOT / "data/world_map"
HAN = re.compile(r"^[\u3400-\u9fff·・（）()〇零一二三四五六七八九十百0-9－— -]+$")
convert = OpenCC("t2s").convert

def clean(s):
    s = convert(s.strip())
    return s if HAN.fullmatch(s) and re.search(r"[\u3400-\u9fff]", s) else None

def normalized(s):
    return " ".join(re.findall(r"[^\W_]+", unicodedata.normalize("NFKC", s).casefold()))

def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))

def rewrite_records(path, rows, updates, field):
    # Match the stable ID and the specific string field inside the same row.
    # This also preserves float literals, native spellings and document style.
    if not updates:
        return
    text = path.read_text(encoding="utf-8")
    by_id = {r["id"]: r for r in rows}
    decoder = json.JSONDecoder()
    spans = []
    for m in re.finditer(r'\{\s*"id"\s*:\s*"([^"]+)"', text):
        key = m[1]
        if key not in updates:
            continue
        row = by_id[key]
        chunk, end = decoder.raw_decode(text, m.start())
        if chunk != row:
            raise ValueError(f"ambiguous identity {path}:{key}")
        original = text[m.start():end]
        value = json.dumps(updates[key], ensure_ascii=False)
        if field in row:
            pattern = r'("' + field + r'"\s*:\s*)' + re.escape(json.dumps(row[field], ensure_ascii=False))
            new, n = re.subn(pattern, lambda match: match[1]+value, original, count=1)
            if n != 1:
                raise ValueError(f"missing display field {path}:{key}")
        else:
            new = original[:-1] + ',"' + field + '":' + value + "}"
        spans.append((m.start(), end, new))
    if len(spans) != len(updates):
        raise ValueError(f"unmatched records {path}: {len(spans)} of {len(updates)}")
    chunks = []
    offset = 0
    for start, end, value in spans:
        chunks.extend((text[offset:start], value))
        offset = end
    path.write_text("".join(chunks) + text[offset:], encoding="utf-8")

def apply(args):
    names, rank = {}, {}
    with ZipFile(args.alternates) as archive, archive.open("alternateNamesV2.txt") as stream:
        for raw in stream:
            if b"\tzh" not in raw:
                continue
            row = raw.decode().rstrip("\r\n").split("\t")
            _, geo, lang, value = row[:4]
            if lang.lower() not in {"zh","zh-hans","zh-cn","zh-hant","zh-tw"} or row[6] or row[7]:
                continue
            value = clean(value)
            priority = (lang.lower() in {"zh-hans","zh-cn"}, row[4]=="1", lang=="zh")
            if value and (geo not in rank or priority > rank[geo]):
                names[geo], rank[geo] = value, priority
    if args.wikidata:
        with args.wikidata.open(encoding="utf-8") as stream:
            for row in csv.DictReader(stream,delimiter="\t",quoting=csv.QUOTE_NONE):
                geo = row["?geo"].strip('"')
                lexical = re.match(r'^"([^"\\]+)"(?:@[\w-]+)?$', row["?label"])
                value = clean(lexical[1] if lexical else row["?label"])
                if value:
                    names.setdefault(geo, value)
    by_name = defaultdict(list)
    with ZipFile(args.cities) as archive, archive.open("cities500.txt") as stream:
        for row in csv.reader(TextIOWrapper(stream, encoding="utf-8"), delimiter="\t", quoting=csv.QUOTE_NONE):
            if row[0] not in names:
                continue
            for label in {normalized(row[1]), normalized(row[2])}:
                by_name[label].append((row[8], float(row[5]), float(row[4]), names[row[0]]))
    for path in sorted((WORLD/"city_detail").glob("*/*.json")):
        data = read(path)
        rows = data.get("cities", [])
        updates = {r["id"]: names[r["id"].removeprefix("geonames:")] for r in rows
                   if r["id"].removeprefix("geonames:") in names and not clean(r.get("name_zh", r["name"]))}
        rewrite_records(path, rows, updates, "name")
        if updates:
            print(path.name, len(updates))
    natural = read(args.natural)
    admin = {}
    for feature in natural["features"]:
        props = {k.lower(): v for k,v in feature["properties"].items()}
        val = clean(props.get("name_zh") or props.get("name_zht") or "")
        if val:
            admin[props["adm1_code"]] = val
    path = WORLD/"world_admin1.json"
    rows = read(path)["regions"]
    rewrite_records(path, rows, {r["id"]:admin[r["id"]] for r in rows
                    if not clean(r.get("name_zh","")) and r["id"] in admin}, "name_zh")
    # Historical administrative seats require the source-era spelling AND a
    # matching location. Do not translate a renamed town by position alone.
    for prefix,country in (("france_lower_1900","FR"),("german_administration_1900","DE")):
        path = WORLD/"historical"/(prefix+"_identity.json")
        rows = read(path)["units"]
        updates = {}
        for row in rows:
            if clean(row.get("name_zh", "")) or not row.get("capital_lon_lat"):
                continue
            if normalized(row["name_zh"]) != normalized(row["capital_name"]):
                continue
            lon, lat = row["capital_lon_lat"]
            matches = {v for iso,x,y,v in by_name[normalized(row["capital_name"])] if iso == country
                       and hypot((x-lon)*cos(radians(lat)), y-lat)*111 < 5}
            if len(matches) == 1:
                updates[row["id"]] = matches.pop()
        rewrite_records(path, rows, updates, "name_zh")
        print(path.name, len(updates))

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("alternates", type=Path)
    parser.add_argument("cities", type=Path)
    parser.add_argument("natural", type=Path)
    parser.add_argument("--wikidata", type=Path)
    apply(parser.parse_args())
