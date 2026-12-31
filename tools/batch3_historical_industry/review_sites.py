"""Join independent observed batches to the original 625-site source classification.
Usage: python review_sites.py distinct_active_missing_gates.csv r1-625-factory-source-classification.json out.json
No simulation and no changes to economic state. Input hashes are part of the result.
"""
import csv, hashlib, json, sys
from collections import Counter
from pathlib import Path
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def main():
    observed, register, target = map(Path, sys.argv[1:])
    classified = json.loads(register.read_text())["all"]
    indexed = {r["site"]: r for r in classified}
    if len(indexed) != len(classified):
        raise ValueError("duplicate registry site")
    rows, seen = [], set()
    with observed.open(newline="") as stream:
        for record in csv.DictReader(stream):
            key, recipe, missing = (record[k] for k in ("site", "recipe", "missing_gate"))
            if key in seen: raise ValueError(key)
            seen.add(key)
            row = indexed[key]
            daily = row["positive_incremental_batches_by_day"]
            if not any(v > 0 for v in daily) or row["method"] != recipe or row["polity"] != record["polity"] or missing not in row["missing_all_checked_owner_routes"]:
                raise ValueError(f"no matching active observation: {key}")
            why = {"sawmill":"sawing already installed, not making a furnace",
                   "oil_press":"operating an installed press, not making machine tools",
                   "freight_network":"operating installed transport, not making iron"}.get(recipe,
                   "operating registered base equipment, not establishing its fabrication or a new installation")
            rows.append(dict(site=key,polity=row["polity"],recipe=recipe,missing_knowledge=missing,
                registration=row["type"],incremental_batches_by_observed_day=daily,
                finding=why, named_in_base_historical_register=(row["type"]=="named_historical"),
                independently_verified_real_world_firm=None,
                grants_technology=False, proves_new_build_or_upgrade=False,proves_detailed_historical_output=False))
    rows.sort(key=lambda r:r["site"])
    counts = lambda field: dict(sorted(Counter(r[field] for r in rows).items()))
    report=dict(source_sha256={p.name:digest(p) for p in (observed,register)},site_register_count=len(indexed),
        active_distinct_sites=len(rows),by_recipe=counts("recipe"),by_missing=counts("missing_knowledge"),
        by_registration=counts("registration"),basis="1fb9b255, existing opening/type and independent two-day receipts, never a census of national industrial skills",
        qualification="A paid subscription/installed base line is physical game evidence only. Neither a real-world individual firm observation nor transferable organization research. Not permission to duplicate, construct or retrofit; no exception to actual input/payroll/capacity gates.",
        rows=rows)
    target.write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
if __name__=="__main__":main()
