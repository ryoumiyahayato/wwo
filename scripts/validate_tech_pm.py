"""Validate the standalone PM data against the shipped catalogs. Python 3.10+."""
import json
from decimal import Decimal
from fractions import Fraction
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"
FIELDS = set("""
    id recipe name_zh requires inputs_milli labor hours_per_worker batches_per_day
    primary_output outputs_milli losses_milli source_kg residue_kg
    retrofit_centimes retrofit_days equipment_zh equipment_milli
""".split())


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate key {key}")
        result[key] = value
    return result


def read(path):
    return json.loads((DATA / path).read_text(encoding="utf-8"), parse_float=Decimal,
                      object_pairs_hook=unique)


def positive(n):
    return type(n) is int and n > 0


def validate():
    market = read("alpha/commodity_market_1900.json")
    goods = {g["commodity_id"]: g for g in market["commodities"]}
    recipes = {r["recipe_id"]: r for r in market["recipes"]}
    tech = read("world_map/historical/tech_tree_1900.json")["technologies"]
    people = read("characters/character_generation.json")
    jobs = {o["id"]: o["skill_bases"] for o in people["occupations"]}
    catalog = read("alpha/tech_pm_1900_1925.json")
    require(catalog.keys() == {"basis", "methods"}, "unknown catalog field")
    methods = unique((m["id"], m) for m in catalog["methods"])
    groups = {m["recipe"] for m in methods.values()}
    require(groups and groups <= recipes.keys(), "unknown recipe")
    mixes = set()

    def total(amounts, field):
        return sum(q * goods[g][field] for g, q in amounts.items())

    for key, m in methods.items():
        require(FIELDS <= m.keys() <= FIELDS | {"packaging"}, f"{key} missing or unexpected fields")
        require(m["requires"] and set(m["requires"]) <= tech.keys(), f"{key} technology")
        require(all(1900 <= tech[t]["available_from"] <= 1925 for t in m["requires"]), key)
        require(m["equipment_zh"] and m["name_zh"] and m["hours_per_worker"] <= 24, key)
        inputs, outputs = m["inputs_milli"], m["outputs_milli"]
        lost, kit = m["losses_milli"], m["equipment_milli"]
        require(kit.keys() == {"machinery"}, f"{key} unsupported equipment")
        require(inputs.keys() | outputs.keys() | lost.keys() | kit.keys() <= goods.keys(),
                f"{key} unknown commodity")
        require(m["primary_output"] in outputs, f"{key} no main product")
        require(m["source_kg"].keys() <= {"deposit", "air_water", "pasture", "field"}, key)
        for n in (m["hours_per_worker"], m["batches_per_day"], m["retrofit_days"],
                  m["retrofit_centimes"], *kit.values(), *inputs.values(),
                  *outputs.values(), *lost.values(), *m["source_kg"].values()):
            require(positive(n), f"{key} quantity {n}")
        roles = {}
        for post in m["labor"]:
            require(post.keys() <= {"occupation_id", "skill_id", "workers"}, f"{key} labor fields")
            job, skill = post["occupation_id"], post.get("skill_id", "")
            require(job in jobs and positive(post["workers"]), f"{key} occupation {job}")
            if "skill_id" in post:
                require(skill in people["skill_keys"] and skill in jobs[job], f"{key} skill {skill}")
            require((job, skill) not in roles, f"{key} repeated job")
            roles[job, skill] = post["workers"]
        crew = sum(roles.values())
        mix = (m["recipe"], tuple(sorted((role, Fraction(n, crew)) for role, n in roles.items())))
        require(len(roles) >= 2 and mix not in mixes, f"{key} missing or proportional staffing")
        mixes.add(mix)

        if key == m["recipe"]:
            original = recipes[key]
            require(crew == original["workers_per_batch"] and m["hours_per_worker"] == 8
                    and m["batches_per_day"] == 1, f"{key} legacy workforce")
            gross = outputs.copy()
            for product, n in lost.items():
                gross[product] = gross.get(product, 0) + n
            for side, actual in (("inputs", inputs), ("outputs", gross)):
                expected = {r["commodity_id"]: r["units"] * 1000 for r in original[side]}
                require(actual == expected, f"{key} legacy {side} changed")
        if "packaging" in m:
            pack = m["packaging"]
            require(pack.keys() == {"sacks", "jute_grams_per_sack", "cement_kg_per_sack"}
                    and all(map(positive, pack.values())), key)
            require(pack["sacks"] * pack["jute_grams_per_sack"] == inputs["jute"] * 1000
                    and pack["sacks"] * pack["cement_kg_per_sack"] == outputs["cement"], key)
        require(type(m["residue_kg"]) is int and m["residue_kg"] >= 0, key)
        gross_mass = total(inputs, "unit_mass_kg") + 1000 * sum(m["source_kg"].values())
        sold_mass = total(outputs, "unit_mass_kg")
        require(gross_mass == sold_mass + total(lost, "unit_mass_kg") + 1000 * m["residue_kg"],
                f"{key} mass")
        margin = total(outputs, "base_price_centimes") - total(inputs, "base_price_centimes")
        require(margin > 0, f"{key} nonpositive opening material margin")

    require(all(methods[g]["recipe"] == g for g in groups), "missing base method")
    for method in ("farm_livestock.dairy", "farm_livestock.chilled"):
        row = methods[method]
        require(row["outputs_milli"].keys() == {"milk"}
                and row["outputs_milli"]["milk"] + row["losses_milli"]["milk"] == 6000, method)
    require(methods["farm_livestock.beef"]["outputs_milli"].keys() == {"meat", "hides"}, "beef")
    print(f"{len(methods)} methods, {len(groups)} legacy recipes. IDs, staffing, mass and margins OK.")


if __name__ == "__main__":
    validate()
