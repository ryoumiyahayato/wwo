"""Validate only the standalone 1900–1925 production methods. Python 3.10+."""
import json
from decimal import Decimal
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"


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


def validate():
    market = read("alpha/commodity_market_1900.json")
    goods = {g["commodity_id"]: g for g in market["commodities"]}
    recipes = {r["recipe_id"]: r for r in market["recipes"]}
    tech = read("world_map/historical/tech_tree_1900.json")["technologies"]
    rows = read("alpha/tech_pm_1900_1925.json")["methods"]
    methods = unique((m["id"], m) for m in rows)
    groups = {m["recipe"] for m in rows}
    require(groups and groups <= recipes.keys() and "machinery" in goods, "unknown recipe or equipment")
    for group in groups:
        base, original = methods[group], recipes[group]
        require(base["recipe"] == group and base["crew"] == original["workers_per_batch"]
                and base["hours_per_worker"] == 8 and base["batches_per_day"] == 1, group)
        for side in ("inputs", "outputs"):
            expected = {r["commodity_id"]: r["units"] * 1000 for r in original[side]}
            require(base[side + "_milli"] == expected, f"{group} legacy {side} changed")
    for key, m in methods.items():
        base = methods[m["recipe"]]
        require(m["requires"] and set(m["requires"]) <= tech.keys(), f"{key} technology")
        require(all(1900 <= tech[t]["available_from"] <= 1925 for t in m["requires"]), key)
        require(m["equipment_zh"] and m["name_zh"] and m["hours_per_worker"] <= 24, key)
        inputs, outputs = m["inputs_milli"], m["outputs_milli"]
        require(inputs.keys() | outputs.keys() <= goods.keys(), f"{key} unknown commodity")
        require(outputs and outputs.keys() >= base["outputs_milli"].keys(), f"{key} products")
        for n in (m["crew"], m["hours_per_worker"], m["batches_per_day"], m["retrofit_days"],
                  m["retrofit_centimes"], m["machinery_milli"], *inputs.values(),
                  *outputs.values(), *m["source_kg"].values()):
            require(type(n) is int and n > 0, f"{key} quantity {n}")

        def total(amounts, field):
            return sum(q * goods[g][field] for g, q in amounts.items())

        loss = m.get("milk_loss_bp", 0)
        require(type(loss) is int and 0 <= loss < 10000 and (not loss or "milk" in outputs), key)
        require(type(m["residue_kg"]) is int and m["residue_kg"] >= 0, key)
        gross_mass = total(inputs, "unit_mass_kg") + 1000 * sum(m["source_kg"].values())
        require(gross_mass == total(outputs, "unit_mass_kg") + 1000 * m["residue_kg"], f"{key} mass")
        sold = outputs.copy()
        if "milk" in sold:
            sold["milk"] = sold["milk"] * (10000 - loss) // 10000
        margin = total(sold, "base_price_centimes") - total(inputs, "base_price_centimes")
        require(margin > 0, f"{key} nonpositive opening material margin")
        if key != m["recipe"]:
            require(inputs != base["inputs_milli"] or m["crew"] < base["crew"]
                    or loss < base.get("milk_loss_bp", 0), f"{key} output-only upgrade")
    milk = methods["farm_livestock"]["milk_loss_bp"]
    require(milk == goods["milk"]["spoilage_bp_per_day"]
            and methods["farm_livestock.chilled"]["milk_loss_bp"] < milk, "milk loss")
    print(f"{len(rows)} methods, {len(groups)} legacy recipes. Mass and base-price margins OK.")


if __name__ == "__main__":
    validate()
