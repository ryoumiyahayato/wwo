"""New-world Batch X inputs through Batch AB. Cash in centimes, wages in millicentimes."""
from collections import Counter
from pathlib import Path
import json
import math

root = Path(__file__).resolve().parents[2] / "wwo-population-foundation-v32"
def read(name):
    return json.loads((root / "data" / name).read_text(encoding="utf-8-sig"))

t = read("alpha/historical_world_economy_1900/countries_compact.json")
rows = [dict(zip(t["field_order"], x)) for x in t["rows"]]
legacy = read("alpha/historical_world_economy_1900/pre_batch_x_zeros.json")
print("legacy districts, economies", len(legacy["districts"]), len(legacy["economies"]))
print("current entries for legacy economies", sum(r["entity_id"] in legacy["economies"] for r in rows))
weights = {x["entity_id"]: x["population_value"] * max(1, x["gdp_pc_value"]) for x in rows}
world = 11620000000 * 100000 // 193
metal = (8659900000 * 100000 // 193) // 5
cash = world - metal
ceilings = {}
prior = total = 0
for k in sorted(weights):
    total += weights[k]
    end = metal * total // sum(weights.values())
    ceilings[k] = end - prior
    prior = end
hist = "world_map/historical/"
polities = read(hist + "political_units_1900.json")["units"]
active = [p for p in polities if p["valid_from"] <= "1900-01-01" <= p["valid_to"]]
bindings = {p["id"]: p["id"] for p in polities if p["id"] in weights}
for m in read(hist + "major_economy_polity_crosswalk_1900.json")["records"]:
    for k in m["polity_ids"]:
        bindings[k] = m["economy_entity_id"]
issuers = [bindings[p["id"]] for p in active if p["relationship"] in ("independent_state", "belligerent_state") and p["id"] in bindings]
imports = sum(x//7 for x in ceilings.values())
domestic = {u: x - x//7 for u,x in ceilings.items()}
reserve = 0
for u in issuers:
    n = domestic[u]//10
    reserve += n
    domestic[u] -= n
groups = [o for o in read(hist + "civic_organizations_1900.json")["organizations"] if o["organization_kind"] == "Conglomerate"]
bank_units = {bindings.get(o["polity"], o["polity"]) for o in groups}
print("population, weights, units", sum(r["population_value"] for r in rows),total,len(weights))
print("money",world,metal,cash,100*cash/world,100*metal/world)
print("imports, domestic after earmark, issue reserve",imports,sum(domestic.values()),reserve)
print("active, issuers, groups, bank units", len(active),len(issuers),len(groups),len(bank_units))
print("bank candidate units metal",sum(ceilings[u] for u in bank_units))
print("largest",sorted(ceilings.items(),key=lambda x:-x[1])[:5])
print("top five share",100*sum(sorted(ceilings.values())[-5:])/metal)
print("caps",cash//4,cash//20,(cash-(cash-11*len(weights)+11)//12)//2)
catalog = read("alpha/commodity_market_1900.json")
goods = {g["commodity_id"]:g for g in catalog["commodities"]}
plants = read(hist + "industrial_enterprises_1900.json")["sites"]
methods = {m["id"]:m for m in read("alpha/tech_pm_1900_1925.json")["methods"]}
print("goods, nonservice",len(goods),sum(g["category"]!="local_service" for g in goods.values()))
print("sites, recipes, polities",len(plants),len({p["recipe"] for p in plants}),len({p["polity"] for p in plants}))
reference_count = 629  # Prior audit cohort, not a fresh count of generated plants.
print("coverage against earlier cohort",100*len(plants)/reference_count)
print("scaled historical plants", sum("1/100 catalogue batch" in p["source"] for p in plants))

# Day-zero default methods. Keep Rust's ordered accumulation and positive rounding.
def value(qtys):
    v = 0.
    for g,q in sorted(qtys.items()):
        v += float(goods[g]["base_price_centimes"]) * q / 1000.
    return v
def weight(j):
    return 2. if j.get("skill_id") == "engineering" else 1.5 if j["occupation_id"] == "skilled_worker" else 1.
def nearest(v):
    return int(v) + int(v-int(v) >= .5)

horizons = Counter()
daily = horizon = no_inputs = no_input_budget = lower = 0
for p in plants:
    m = methods[p["recipe"]]
    sales = value(m["outputs_milli"])
    payroll = .72 * max(sales - value(m["inputs_milli"]), .10 * sales)
    hours = m["hours_per_worker"]
    rate = payroll * 10000. / (10. * sum(j["workers"] * weight(j) for j in m["labor"]) * hours)
    labor = sum(max(1, nearest(rate * weight(j))) * j["workers"] * hours for j in m["labor"])
    shifts = p["daily_capacity"] * m["batches_per_day"]
    days = 30 + min(30,max((math.ceil(g["target_stock_days"]) for k in m["inputs_milli"]
                    if (g:=goods[k])["category"] != "local_service" and g["international_liquidity_units"] > 0 and g["unit_mass_kg"] > 0),default=0))
    horizons[days] += 1
    daily += labor * shifts
    horizon += labor * shifts * days
    floor_materials = 0.
    for g,q in sorted(m["inputs_milli"].items()):
        floor_materials += max(1, math.floor(.65 * goods[g]["base_price_centimes"])) * float(q) / 1000.
    lower += math.ceil(labor/1000. + floor_materials) * shifts * days
    if not m["inputs_milli"]:
        no_inputs += 1
        no_input_budget += math.ceil(labor/1000.) * shifts * days
print("target days and counts",sorted(horizons.items()))
print("daily wages, horizon wages in millicentimes",daily,horizon)
print("no material sites and exact target",no_inputs,no_input_budget)
print("static site operating target lower bound",len(plants),lower)
