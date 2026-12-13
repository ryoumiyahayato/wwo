#!/usr/bin/env python3
"""1900 household and institutional demand audit at 98b6d2bb. Python 3.10+.

Read only the formal catalogue, opening data and Rust rules. Write the two
reports under docs/economy. No host process, network or third-party packages.
"""
from __future__ import annotations

import json
import math
import re
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "rust/strategic-host/src"
DATA = ROOT / "data"
HIST = DATA / "world_map/historical"
POP = DATA / "historical_population_1900"
ALPHA = DATA / "alpha"
REPORT = ROOT / "docs/economy/1900_household_and_org_demand_audit"
DAY = "1900-01-01"
BP = 10_000
LABELS = {
    "manual": "体力与服务工人", "smallholder": "小农与自营者", "salaried": "受薪与专业人员",
    "proprietor": "业主与食利者", "unclassified": "未分类",
}
STAPLES = ("bread", "flour", "rice", "maize", "potatoes", "rye")
REPLACEMENTS = {"wheat": "热量替代", "timber": "煤炭缺货替代"}
AGES = [(0, 4), (5, 12), (13, 17), (18, 34), (35, 64), (65, 150)]


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def rust(file):
    return (SRC / file).read_text(encoding="utf-8")


def indexed(rows, key):
    out = {}
    for row in rows:
        value = row[key]
        if not value or value in out:
            raise ValueError(f"Invalid or duplicate {key}: {value}")
        out[value] = row
    return out


def vector(text):
    return [float(s.strip()) for s in text.split(",") if s.strip()]


def between(text, start, end):
    return text.split(start, 1)[1].split(end, 1)[0]


class Rules:
    """Read the matching tables from Rust. Mirror arithmetic in basket and scale_bp."""
    def __init__(self):
        profiles = rust("formal_population/profiles.rs")
        household = rust("formal_population/households.rs")
        social = rust("formal_population/social.rs")
        local = rust("formal_macro/local.rs")
        self.demand = read(ALPHA / "household_demand_1900.json")
        self.tiers = self.demand["commodities"]
        self.profiles = self.demand["profiles"]
        self.savings_days = int(between(rust("formal_household/demand.rs"), "const SAVINGS_DAYS: u64 = ", ";"))
        self.roots = {}
        for ids, region in re.findall(r'((?:"\w+"\s*\|\s*)*"\w+")\s*=>\s*(\w+)', between(
                profiles, "match root {", "fn age_analogue")):
            self.roots.update(dict.fromkeys(re.findall(r'"(\w+)"', ids), region))
        self.north = re.findall(r'"(\w+)"', between(profiles, '"qing_empire" if [', "].iter()"))
        self.staples = {k: vector(v) for k, v in re.findall(
            r'(\w+)\s*=>\s*\[([\d., ]+)\]', between(profiles, "fn staples", "fn fuel"))}
        self.fuel = {}
        for names, values in re.findall(r'([\w |]+)=>\s*\(([\d., ]+)\)', between(profiles, "fn fuel", "fn sectors")):
            self.fuel.update(dict.fromkeys([s.strip() for s in names.split("|")], vector(values)))
        self.analogues = {}
        for regions, urban, source in re.findall(r'\(([\w |]+), (\w+)\) => "([^"]+)"',
                                                between(profiles, "fn age_analogue", "fn staples")):
            for region in regions.split(" | "):
                for flag in (True, False):
                    if urban in ("_", str(flag).lower()):
                        self.analogues[region, flag] = source
        self.age_weights = vector(between(household, "self.age_dist.iter().zip([", "]"))
        self.kcal = {k: float(v) for k, v in re.findall(
            r'\("(\w+)", ([\d.]+)\)', between(household, "for ((id, kcal_per_kg)", ".into_iter()"))}
        self.class_labels = {}
        rows = re.findall(r'\("([^"]+)", (\d+)\)', between(social, "fn household_classes", "impl Population"))
        self.class_bp = {True: [int(bp) for _, bp in rows[:4]], False: [int(bp) for _, bp in rows[4:]]}
        for i, (name, _) in enumerate(rows[:4]):
            self.class_labels[name] = i
        for names, i in re.findall(r'((?:"[^"]+"\s*\|\s*)*"[^"]+")\s*=> Some\((\d)\)',
                                   between(social, "match label.as_str()", "other =>")):
            self.class_labels.update(dict.fromkeys(re.findall('"([^"]+)"', names), int(i)))
        self.wages = vector(between(local, "let wages_by_class = [", "]"))
        self.sales = vector(between(local, "let sales_by_class = [", "]"))
        self.display = [vector(values) for values in re.findall(
            r'=> \(([\d., ]+)\)', between(household, "fn household_class_factor", "fn regional_basket"))]
        if [p["class"] for p in self.profiles] != list(LABELS) or set(self.staples) != set(self.fuel):
            raise ValueError("Review Rust class order or region tables")

    def region(self, root, pool):
        if root == "qing_empire" and any(s in pool for s in self.north):
            return "NorthChina"
        return self.roots.get(root, "Other")

    def market_classes(self, n, urban, observation=None):
        counts = [0] * 5
        if observation:
            labels = sorted(observation["counts"])
            weights = [observation["counts"][s] for s in labels] + [observation["unknown"]]
            for label, count in zip(labels, apportion(n, weights)):
                if label in self.class_labels:
                    counts[self.class_labels[label]] += count
        remaining = n - sum(counts)
        assigned = cumulative = 0
        for i, bp in enumerate(self.class_bp[urban]):
            cumulative += bp
            total = remaining * cumulative // BP
            counts[i] += total - assigned
            assigned = total
        counts[4] = n - sum(counts)
        return counts

    def scale_bp(self, i, tier, cash, income, basic, price=1, reference=1):
        """formal_household/demand.rs scale_bp, before stock and stage budgets."""
        if tier == "survival":
            return BP
        if min(cash, basic, price, reference) <= 0:
            return 0
        profile = self.profiles[i]
        earned = max(0, min(income, cash) - basic)
        budget = earned + (max(0, cash - basic) - earned) // self.savings_days
        means = budget * BP // basic
        if tier == "ordinary":
            scale = (means * 4 * BP // (BP + means)) * profile["preference_bp"] // BP
        elif tier == "affluent":
            reserve = basic * profile["reserve_days"]
            savings = max(0, cash - max(income, basic))
            excess = max(0, means - profile["affluent_threshold_bp"])
            scale = min(16 * BP, excess * profile["preference_bp"] // BP)
            if reserve:
                scale = scale * min(savings, reserve) // reserve
        else:
            raise ValueError(tier)
        elasticity = self.demand["price_elasticity_bp"][1 if tier == "ordinary" else 2]
        ratio = max(1, price * BP // reference)
        adjustment = abs(ratio - BP) * elasticity // BP
        return scale * BP // (BP + adjustment if ratio >= BP else max(BP // 2, BP - adjustment))

    def basket(self, goods, region, urban, people=1, adults=1.0):
        """market_household_inputs passes work=1, restricted=0. Return catalogue units/day."""
        cold, marketed = self.fuel[region]
        u = 1.25 if urban else .85
        fish = 2.1 if region in ("EastAsia", "TropicalAsia") else (
            .55 if region in ("NorthChina", "Continental", "SouthAsia") else 1.)
        electric = region in ("Atlantic", "Continental", "NorthAmerica")
        dairy = .24 if region in ("EastAsia", "TropicalAsia", "SouthChina") else (1.35 if electric else .8)
        tea = 1.9 if region in ("EastAsia", "NorthChina", "SouthChina", "SouthAsia") else (
            .40 if region in ("LatinAmerica", "Mediterranean") else .85)
        shares = list(self.staples[region])
        if not urban:
            home = shares[0] * .15
            shares[0] -= home
            shares[1] += home
        kg = {g: 1480 * share / self.kcal[g] for g, share in zip(STAPLES, shares)}
        kg.update({
            "pulses": .050, "meat": .067*u, "fish": .027*fish, "milk": .135*dairy, "butter": .009*dairy,
            "vegetable_oil": .023*(1.1 - dairy*.18), "salt": .010, "sugar": .029*u, "preserved_food": .012*u,
            "tea": .0032*tea, "coffee": .006*(1.5 - tea*.44), "cocoa": .0011*u, "tobacco": .002*u,
            "fine_wine_spirits": .012*u, "coal": (.24 + cold*.42)*min(.92, marketed*u),
            "kerosene": .016*(1 - marketed*.40), "cotton_cloth": .005*u, "wool_cloth": .002*cold,
            "glass": .003*u, "copper": .0004*u, "candles_matches": .0025, "soap": .0085*u, "paper": .0066*u,
        })
        annual = {
            "clothing": (1.55 + cold*.55)/1000, "leather_goods": (.55 + cold*.1)/1000,
            "fine_clothing": .12*u/100, "silk_goods": .025*u/100, "jewelry_watches": .022/100,
            "porcelain_fine_glass": .14/100, "perfume_cosmetics": .092/100, "cigars": .62*u/1_000_000,
            "electricity_service": .002 if urban and electric else 0.,
        }
        daily = {g: q * adults / goods[g]["unit_mass_kg"] for g, q in kg.items()}
        daily.update({g: q * people / 365 for g, q in annual.items()})
        return daily


def apportion(n, weights):
    total = sum(weights)
    counts = [n*w // total for w in weights]
    order = sorted(range(len(weights)), key=lambda i: (-(n*weights[i] % total), i))
    for i in order[:n - sum(counts)]:
        counts[i] += 1
    return counts


def opening(countries, rules):
    """Rebase inherited v45 partitions before assigning ages or classes."""
    manifest = read(POP / "runtime-manifest.json")
    files = manifest["versions"][str(manifest["current_version"])]
    version = manifest["current_version"]
    groups, exact = {}, set()
    while version:
        layer = read(POP / manifest["versions"][str(version)]["opening"])
        for row in layer["groups"]:
            groups.setdefault(row["unit_id"], row)
        exact.update(layer.get("exact_inherited_places", {}).values())
        version = layer.get("inherits")
    crosswalk = read(HIST / "major_economy_polity_crosswalk_1900.json")["census_roots"]
    leaves, aggregates = defaultdict(dict), defaultdict(list)
    replacements, residuals, original = {}, {}, {}
    urban, parent = {}, {}
    for root, group in groups.items():
        mapping = crosswalk.get(root, {})
        targets = group.get("collective_scope", {}).get("polity_ids", sorted(mapping))
        if targets:
            replacements[root] = targets
        reverse = {v: k for k, v in mapping.items()}
        residuals[root] = group.get("legacy_unlocated_balance", group.get("research_unlocated_balance", 0))
        if not group["units"]:
            original[root] = group["population_value"]
            parent[root], urban[root] = root, False
        for leaf in group["units"]:
            pool = leaf["unit_id"]
            parent[pool] = reverse.get(pool, root)
            urban[pool] = bool(leaf.get("urban_municipality") or leaf.get("coextensive_place") or pool in exact)
            leaves[parent[pool]][pool] = original[pool] = leaf["population_value"]
            if leaf.get("statistical_parent"):
                aggregates[leaf["statistical_parent"]].append(pool)
    pools = {}
    for root, country in countries.items():
        ids = sorted(leaves[root])
        weights = [leaves[root][i] for i in ids] + [residuals.get(root, 0)]
        total = country["population_value"]
        counts = apportion(total, weights) if ids else [total]
        pools.update(zip(ids + [root], counts))
        parent[root], urban[root] = root, False
    adults = opening_adults(read(POP / files["demography"])["groups"], pools, aggregates, replacements,
                            original, parent, urban, rules)
    social = {r["unit_id"]: r["marginal_distributions"].get("class")
              for r in read(POP / files["social"])["regions"]}
    segments = defaultdict(list)
    for pool, n in sorted(pools.items()):
        if n:
            root = parent[pool]
            classes = rules.market_classes(n, urban[pool], social.get(pool))
            segments[root].append((rules.region(root, pool), urban[pool], n, adults[pool], classes))
    return segments, manifest["current_version"]


def opening_adults(rows, pools, aggregates, replacements, original, parent, urban, rules):
    """Age-band allocation before named claims. Follow demography.rs cell and capacity order."""
    sources = indexed(rows, "unit_id")
    covered = {p for k in sources for p in aggregates.get(k, [k])}
    modeled = {}
    for pool, n in original.items():
        if pool in covered:
            continue
        key = rules.region(parent[pool], pool), urban[pool]
        ref = sources.get(rules.analogues.get(key))
        if ref and not ref.get("sex_only"):
            modeled[pool] = dict(ref, opening_total=n, unclassified_opening_residents=(
                n * ref.get("unclassified_opening_residents", 0) // ref["opening_total"]))
    adults = {p: .89*n for p, n in pools.items()}
    for source, group in {**sources, **modeled}.items():
        for target in replacements.get(source, [source]):
            ids = aggregates.get(target, [target])
            room = [pools[p] for p in ids]
            capacity = sum(room)
            unknown = group.get("unclassified_opening_residents", 0)
            classified = apportion(capacity, [unknown, group["opening_total"]-unknown])[1]
            cells = []
            for band in group["bands"]:
                for sex in ("female", "male"):
                    if band[sex]:
                        q, rem = divmod(band[sex]*classified, group["observed_total"])
                        cells.append((-rem, band["id"] + ":" + sex[0], q, band))
            extra = classified - sum(x[2] for x in cells)
            for rank, (_, _, q, band) in enumerate(sorted(cells)):
                count = q + int(rank < extra)
                if not count:
                    continue
                factor = age_factor(band, rules.age_weights)
                prefix = assigned = 0
                for i, pool in enumerate(ids):
                    prefix += room[i]
                    through = prefix * count // capacity
                    n = through - assigned
                    room[i] -= n
                    adults[pool] += n * (factor - .89)
                    assigned = through
                capacity -= count
    return adults


def age_factor(band, weights):
    lo = band.get("age_min")
    if lo is None:
        return .89
    hi = band.get("age_max")
    if hi is None:
        hi = max(100, lo)
    return sum(max(0, min(hi, b) + 1 - max(lo, a)) * w for (a, b), w in zip(AGES, weights)) / (hi + 1 - lo)


def basic_parts(daily, goods, tiers):
    amounts = {"food": 0., "clothing": 0., "fuel": 0.}
    for good, qty in daily.items():
        if tiers[good] == "survival":
            key = "clothing" if good == "clothing" else "fuel" if good in ("coal", "timber") else "food"
            amounts[key] += qty * goods[good]["base_price_centimes"]
    return amounts


def opening_cash(n, income, goods):
    # formal_macro.rs::daily_demand and local.rs::open_local (till/7).
    ratio = min(3., max(.25, income/2200))
    total = 0.
    for good in goods.values():
        factor = min(3.5, max(.3, 1 + (ratio-1)*good["income_elasticity_bp"]/BP))
        total += good["base_daily_units_per_million"]*n/1_000_000 * factor * good["base_price_centimes"]
    return total*7/7


def invoice(milli, price):
    return (milli * price + 999) // 1000


def rounded_bill(daily, share, goods, rules):
    milli = {k: math.floor(q*share*1000) for k, q in daily.items()}
    basic = sum(invoice(n, goods[k]["base_price_centimes"]) for k, n in milli.items()
                if rules.tiers[k] == "survival")
    return milli, basic


def normalized_profiles(goods, rules):
    result = {}
    for region in rules.staples:
        for urban in (False, True):
            daily = rules.basket(goods, region, urban)
            parts = basic_parts(daily, goods, rules.tiers)
            result[f"{region}.{'urban' if urban else 'rural'}"] = {
                "units_per_million": {g: round(q*1e6, 9) for g, q in daily.items()},
                "basic_per_person": round(sum(parts.values()), 9),
                "parts": {k: round(v, 9) for k, v in parts.items()},
            }
    return result


def polity_row(unit, country, pools, goods, rules, civic, sites):
    n = country["population_value"]
    daily, mix = defaultdict(float), Counter()
    for region, urban, people, adults, _ in pools:
        mix[f"{region}.{'urban' if urban else 'rural'}"] += people
        for g, q in rules.basket(goods, region, urban, people, adults).items():
            daily[g] += q
    cash = opening_cash(n, country["gdp_pc_value"], goods)
    parts = basic_parts(daily, goods, rules.tiers)
    counts = [sum(p[4][i] for p in pools) for i in range(5)]
    total = sum(parts.values())
    classes = {}
    for i, profile in enumerate(rules.profiles):
        share = counts[i]/n
        if not share:
            classes[profile["class"]] = {"residents": 0, "basic_bill": None, "basic_per_person": None}
            continue
        milli, bill = rounded_bill(daily, share, goods, rules)
        wallet = math.floor(cash*share)
        scales = {tier: rules.scale_bp(i, tier, wallet, 0, bill) for tier in ("ordinary", "affluent")}
        # A common per-capita net income is distributed by the wage or sales claims.
        def income_floor(weights):
            return bill * sum(x*w for x, w in zip(counts, weights)) / (n * counts[i] * weights[i])
        classes[profile["class"]] = {
            "residents": counts[i], "basic_bill": bill, "basic_per_person": round(bill/counts[i], 9),
            "opening_wallet": wallet, "covers_unrounded": wallet >= total*share,
            "shortfall": max(0, bill-wallet), "scale_bp_no_income": scales,
            "income_floor_wages_only": round(income_floor(rules.wages), 9),
            "income_floor_sales_only": round(income_floor(rules.sales), 9),
            "lost_to_milli": [k for k, q in daily.items() if q and milli[k] == 0],
            "lost_to_scale": [k for k, m in milli.items() if m and rules.tiers[k] != "survival"
                              and m*scales[rules.tiers[k]]//BP == 0],
        }
    active = unit["valid_from"] <= DAY <= unit["valid_to"]
    return {
        "name": unit["name_zh"], "active": active, "relationship": unit["relationship"],
        "political_government": active and unit["relationship"] in ("independent_state", "belligerent_state"),
        "residents": n, "adults_equivalent": round(sum(p[3] for p in pools), 6),
        "pools": len(pools), "region_counts": dict(mix), "gdp_pc_value": country["gdp_pc_value"],
        "opening_cash_per_person": round(cash/n, 9), "basic_per_person": round(total/n, 9),
        "parts": {k: round(v/n, 9) for k, v in parts.items()},
        "classes": classes, "civic_counts": dict(civic), "listed_sites": sites,
    }


def class_summary(polities, rules):
    result = {}
    for i, p in enumerate(rules.profiles):
        key = p["class"]
        pairs = [(u, u["classes"][key]) for u in polities.values() if u["classes"][key]["residents"]]
        n = sum(c["residents"] for _, c in pairs)
        def weighted(field):
            if not n:
                return None
            return round(sum(c[field]*c["residents"] for _, c in pairs)/n, 8)
        lost = Counter(g for _, c in pairs for g in c["lost_to_milli"])
        scaled = Counter(g for _, c in pairs for g in c["lost_to_scale"])
        result[key] = {
            **p, "scale_at_means_one": {tier: rules.scale_bp(i, tier, 50000, 15000, 10000)
                                        for tier in ("survival", "ordinary", "affluent")},
            "label": LABELS[key], "display_factors": rules.display[i],
            "wage_weight": rules.wages[i], "sales_weight": rules.sales[i],
            "rural_bp": (rules.class_bp[False]+[0])[i], "urban_bp": (rules.class_bp[True]+[0])[i],
            "residents": n, "units": len(pairs),
            "basic_per_person": round(sum(c["basic_bill"] for _, c in pairs)/n, 9) if n else None,
            "before_rounding": round(sum(u["basic_per_person"]*c["residents"] for u, c in pairs)/n, 9) if n else None,
            "income_floor_wages_only": weighted("income_floor_wages_only"),
            "income_floor_sales_only": weighted("income_floor_sales_only"),
            "short_units": sum(c["shortfall"] > 0 for _, c in pairs),
            "short_before_rounding": sum(not c["covers_unrounded"] for _, c in pairs),
            "lost_to_milli_units": dict(lost), "lost_to_scale_units": dict(scaled),
            "ordinary_zero_units": sum(c["scale_bp_no_income"]["ordinary"] == 0 for _, c in pairs),
            "affluent_zero_units": sum(c["scale_bp_no_income"]["affluent"] == 0 for _, c in pairs),
        }
    return result


def commodity_rows(goods, rules, profiles, recipes, sites, events, upkeep):
    result = {}
    named_food = set(re.findall(r'"(\w+)"', between(rust("formal_livelihood.rs"), "const STAPLES:", "];")))
    counts = Counter(site["recipe"] for site in sites)
    for g, good in goods.items():
        rates = [p["units_per_million"].get(g, 0) for p in profiles.values()]
        inputs = [r for r, recipe in recipes.items() if any(x["commodity_id"] == g for x in recipe["inputs"])]
        result[g] = {
            "name": good["name_zh"], "unit": good["unit_name_zh"], "kg": good["unit_mass_kg"],
            "base_price": good["base_price_centimes"], "catalogue_daily_per_million": good["base_daily_units_per_million"],
            "tier": rules.tiers.get(g), "entry": "direct" if any(rates) else "substitution" if g in REPLACEMENTS else "none",
            "range_per_million": [min(rates), max(rates)], "positive_profiles": sum(x > 0 for x in rates),
            "named_food": g in named_food, "input_to": inputs, "listed_sites_using": sum(counts[r] for r in inputs),
            "upkeep_milli": upkeep.get(g, 0), "event_choices": events[g],
        }
    return result


def build():
    rules = Rules()
    catalog = read(ALPHA / "commodity_market_1900.json")
    goods = indexed(catalog["commodities"], "commodity_id")
    recipes = indexed(catalog["recipes"], "recipe_id")
    units = indexed(read(HIST / "political_units_1900.json")["units"], "id")
    table = read(ALPHA / "historical_world_economy_1900/countries_compact.json")
    countries = indexed([dict(zip(table["field_order"], row, strict=True)) for row in table["rows"]], "entity_id")
    if set(countries) != set(units) or len(units) != 151 or len(goods) != 67:
        raise ValueError("Expected the same 151 political and economic IDs and 67 unique commodities")
    segments, version = opening(countries, rules)
    profiles = normalized_profiles(goods, rules)
    sites = read(HIST / "industrial_enterprises_1900.json")["sites"]
    civic = read(HIST / "civic_organizations_1900.json")["organizations"]
    events = [o["effect"] for event in read(HIST / "events_1900.json")["events"] for o in event["options"]
              if o["effect"]["type"] == "procurement"]
    upkeep = {g: int(n) for g, n in re.findall(r'\("(\w+)", (\d+)\)', between(
        rust("formal_ai/industry.rs"), "const UPKEEP:", "fn service_plant"))}
    by_kind = defaultdict(Counter)
    for row in civic:
        by_kind[row["polity"]][row["organization_kind"]] += 1
    listed = Counter(s["polity"] for s in sites)
    polities = {k: polity_row(u, countries[k], segments[k], goods, rules, by_kind[k], listed[k])
                for k, u in sorted(units.items())}
    classes = class_summary(polities, rules)
    rows = commodity_rows(goods, rules, profiles, recipes, sites, Counter(e["good"] for e in events), upkeep)
    return {
        "base": "98b6d2bb", "date": DAY, "population_version": version,
        "basis": "静态目录基价。人口分区按经济单位合并，未扣具名人口、托管人口、迁移预留、救济或替代。"
                 "数量先按账户下取整至千分之一目录单位，再逐品向上取整至分。开局现金情景不加当日收入。"
                 "地区标准表按每人一个成人当量。金额均为分，日成本为分/人/日。源码路径由人工审阅。",
        "coverage": {
            "economic_units": len(polities), "active_polities": sum(p["active"] for p in polities.values()),
            "political_governments": sum(p["political_government"] for p in polities.values()),
            "pools": sum(p["pools"] for p in polities.values()), "residents": sum(p["residents"] for p in polities.values()),
            "goods": len(rows), "household_entries": dict(Counter(v["entry"] for v in rows.values())),
            "recipes": len(recipes), "fixed_sites": len(sites), "site_recipes": dict(Counter(s["recipe"] for s in sites)),
            "civic": len(civic), "civic_units": len({r["polity"] for r in civic}),
            "civic_by_kind": dict(Counter(r["organization_kind"] for r in civic)),
            "procurement_options": len(events), "event_buyers": dict(Counter(e["organization"] for e in events)),
        },
        "classes": classes, "polities": polities, "goods": rows,
        "staple_shares": rules.staples, "fuel": rules.fuel, "regional_profiles": profiles,
        "age_weights": rules.age_weights, "elasticity_bp": rules.demand["price_elasticity_bp"],
        "savings_days": rules.savings_days, "upkeep": upkeep,
        "review_days": int(between(rust("formal_ai.rs"), "const REVIEW_DAYS: i64 = ", ";")),
        "non_household": findings(),
        "recommendations": recommendations(),
    }


# Reviewed call paths. The status is a source review, never inferred from a keyword count.
def reference(file, marker):
    source = rust(file)
    line = source.count("\n", 0, source.index(marker)) + 1
    return f"{file}:{line}"


def findings():
    rows = []

    def add(subject, status, mechanism, gap, priority, *refs):
        rows.append(dict(subject=subject, status=status, mechanism=mechanism, gap=gap,
                         priority=priority, source=[reference(*r) for r in refs]))

    add("开局与生产补料", "实物投入",
        "动态市场工厂用认购金购开局料。日结先用厂存和预付料，不足部分按投入价扣成本、扣库存。直供批次在产地消耗。净盈余入企业账，工资与私企发票共用生产清算资金。",
        "固定厂的开局备料不能算当日采购。一般日结按净额清算，不能把每项投入都记成企业账户向市场逐笔转账。", "—",
        ("formal_bootstrap/opening.rs", "EnterpriseOpening::market_plants("),
        ("formal_enterprise/industry.rs", "fn with_market_plants"),
        ("formal_step.rs", "self.settle_industrial_plants("),
        ("formal_macro/local.rs", "rows[i].inventory = (rows[i].inventory - actual"),
        ("formal_enterprise/market_production.rs", "let settlement = |batches"),
        ("formal_enterprise/market_production.rs", "let withdrawal = (batches"),
        ("formal_ledger/producer_clearing.rs", "fn settle_producer_income"))
    add("企业间交货", "实物交割",
        "既有供货关系按订单交粮。交货成功更新双方货量和账款。商号事件另有主体、数量和本地现货核价。",
        "订单、可选事件和已交付货物须分开计数。商号采购不代表社会组织采购。", "—",
        ("formal_organization_activity.rs", "fn complete_material_order"),
        ("formal_enterprise/material.rs", "fn deliver_material"),
        ("formal_events.rs", 'invalid("event purchaser has no spending account")'))
    add("工厂维修与折旧", "有条件实购",
        "AI 分批复核开局工业目录。排除玩家直管、异常经营、未结贷款、停产与限产等情况。连续两期盈利且边际收益为正、可复工时，预留营运资金，再按较小一期盈余的至多 1/4 逐项购买。成交即耗用。",
        "未见设备随时间磨损、定期折旧或漏修反馈到有效产能。预算或库存不足可跳项。接管减产另有触发。", "P1",
        ("formal_ai.rs", "days[i % PERIOD].plants"),
        ("formal_ai/industry.rs", "fn service_plant"), ("formal_ai/industry.rs", "let eligible ="),
        ("formal_enterprise/credit_market.rs", "fn credit_purchase"),
        ("formal_finance/credit_world.rs", "site.daily_capacity = (site.daily_capacity"))
    add("机器扩产", "实购增产",
        "AI 要求订单缺口、利润、投入可行性和融资能力。留存收益或银行贷款购入 1000 毫单位通用机械，付款扣库后日容量加一批并增加设备价值。",
        "没有直接采购水泥或钢材的扩产清单。钢、铜、煤可通过机器生产配方间接拉动。", "—",
        ("formal_ai/industry.rs", "if !eligible || !signal.feasible"),
        ("formal_finance/credit_world.rs", "fn purchase_plant_investment"))
    add("财政或自筹施工", "付费与工期",
        "商号申请扩建或建新厂。国库或企业向目标市场收款账户按每平方米 1 分付款。有效施工每满一天推进 36 平方米的工期，完工注册生产线。",
        "施工前未见水泥、钢材、机器等工程用料扣库。已付款和等待工期可满足经济侧完工条件。", "P0",
        ("formal_ai.rs", "let (from, to, funded, funds)"),
        ("formal_ai.rs", "let kind = if public"),
        ("formal_enterprise/construction_economy.rs", "fn prepare_construction_economy"),
        ("formal_enterprise/construction_economy.rs", "fn construction_ready"))
    add("货运与铁路", "间接消耗",
        "大宗货运预订运力并支付货款和运费。目的端运费折成货运服务订单信号。货运配方开工才消耗煤和锯材。",
        "运费没有逐票核销货运服务库存。未见铁路设备作为线路扩建或更新的必需投入。没有证据表明每次运输都直接烧煤。", "P0",
        ("formal_macro.rs", "fn book_trade"), ("formal_enterprise/market_production.rs", "fn paid_carriage_units"),
        ("formal_enterprise/market_production.rs", "fn commissioned_orders"))
    add("国库与救济", "实购或征用",
        "税收进入国库。地区赈济买现货并增加消费、减少未满足量。非战时满足盈余和债务条件可购主粮进救济库，日结先抵居民篮子。危机征用转库存，无购买收入。",
        "官员口粮补贴直接进个人账户。救助银行和拨款也不等于商品成交。未见一般行政办公耗材的周期订单。", "P1",
        ("formal_finance.rs", ".remit_levy("), ("formal_ai/government.rs", "let surplus = !war"),
        ("formal_ai/government.rs", "fn circulate_surplus"),
        ("formal_regime/district_policy.rs", ".distribute_relief("), ("formal_macro/local.rs", "fn distribute_relief"),
        ("formal_macro/crises.rs", "fn procure_crisis_relief"), ("formal_macro/local.rs", "let ration="),
        ("formal_organization_registration.rs", "fn settle_official_support"))
    add("公企与财政出资", "归属有条件",
        "生产结算和现金统计按政府主体或政府发起的施工账户认定公有。登记厂企可走统一投入结算。AI 财政代付的项目发起人仍为商号。",
        "财政出资不自动变更产权。未发现所有政府都有公企或由国库统一代购日常原料的依据。", "P1",
        ("formal_economy_read.rs", "let public_accounts:"), ("formal_enterprise/settlement.rs", "let public:"),
        ("formal_ai.rs", 'id: format!("construction:ai_'), ("formal_enterprise/construction_economy.rs", "fn sponsor"))
    add("军队采购", "实购",
        "陆军日结与海军行动均存在国库付款、本地报价、现货扣减及市场入账。海运给养也有采购调用。",
        "仅统计经济接口。可执行入口和实际成交频次须分开，不能把运输可达或编制规模当作已购数量。", "—",
        ("formal_army.rs", "self.procure_army_day("), ("formal_army/ordnance.rs", ".sell_existing_stock("),
        ("formal_navy/operations.rs", "fn naval_purchase"), ("formal_navy/landing.rs", ".naval_purchase("))
    add("商会、财团、工会、政党等", "基金仅有资金流",
        "名录登记时无企业、场址、账户和商品。协调人可另开零余额基金。会费、圈存、救济、服务费、转账、拨款和资本交易经过账本。财团另可在条件满足时设银行。",
        "基金服务费只有金额和收款企业，无商品、数量、报价、扣库或收货。未见自动采购或日耗。不能把登记数当作有余额的基金数。", "P0",
        ("formal_organization_registration.rs", "fn accepts_members"),
        ("formal_organization_registration/directory.rs", "id: civic.id.clone()"),
        ("formal_organization_registration/funds.rs", "fn open_organization_fund"),
        ("formal_organization_registration/funds.rs", "fn post_organization_payment"),
        ("formal_organization_registration/funds.rs", "fn grant_organization_funds"),
        ("formal_organization_registration/funds.rs", "fn trade_organization_capital"),
        ("formal_ai/industry.rs", "fn review_group"))
    return rows


def md_ref(ref):
    path, line = ref.split(":")
    return f"[{path}:{line}](../../rust/strategic-host/src/{path}#L{line})"


def refs(*sources):
    return "、".join(md_ref(reference(*src)) for src in sources)


def table(lines, titles, rows):
    lines.extend(["| " + " | ".join(titles) + " |", "|" + "---|" * len(titles)])
    for row in rows:
        lines.append("| " + " | ".join(map(str, row)) + " |")
    lines.append("")


def fmt(value):
    return "—" if value is None else f"{value:.6f}"


def render(data):
    cov, units = data["coverage"], data["polities"]
    goods, classes = data["goods"], data["classes"]
    national = sum(u["residents"]*u["basic_per_person"] for u in units.values()) / cov["residents"]
    fallback = [u for u in units.values() if any(s.startswith("Other.") for s in u["region_counts"])]
    direct = [g for g, item in goods.items() if item["entry"] == "direct"]
    minimum = min(units.values(), key=lambda u: u["opening_cash_per_person"]/u["basic_per_person"])
    lines = [
        "# 1900 年居民、企业与组织商品需求审计", "",
        f"基点 {data['base']}。人口开局 v{data['population_version']}。"
        f"[逐政体、逐商品和地区明细]({REPORT.name}.json)可按原始 ID 查询。", "",
        f"- {cov['goods']} 种商品中，{len(direct)} 种进入地区原始篮子，{cov['household_entries']['substitution']} 种仅作替代，"
        f"{cov['household_entries']['none']} 种没有居民自动需求。"
        f"按人口加权，生存篮子取整前为 **{national:.6f} 分/人/日**。",
        f"- {cov['economic_units']} 个经济单位合计 {sum(c['units'] for c in classes.values())} 个非空阶层账户。"
        f"开局现金不足以支付一天生存需求的账户数，取整前为 {sum(c['short_before_rounding'] for c in classes.values())}，"
        f"取整后为 {sum(c['short_units'] for c in classes.values())}。"
        "未分类没有人口。小账户部分商品日需求取整后消失。",
        "- 工厂补料、盈利后的维护、机械扩产、财政购粮和军队采购可扣库。"
        "施工缺用料约束，货运只间接拉动燃料。社会组织基金缺商品订单。",
        "", "## 1. 口径与适用范围", "",
        f"政治名册和经济表的 151 个 ID 一致。{cov['active_polities']} 个在开局日有效，"
        f"{cov['political_governments']} 个符合独立或交战政权登记条件。"
        f"当日不在有效期内的 {', '.join(k for k, u in units.items() if not u['active'])} 仍计入经济表。"
        "政府地理记录不保证已开国库或已有余额。", "",
        refs(("formal_bootstrap/historical_places.rs", "fn load_polities"),
             ("formal_bootstrap/opening.rs", "fn load_countries"),
             ("formal_organization_registration/territory.rs", "for office in geography.rows.values()"),
             ("formal_ledger.rs", "fn treasury_account")), "",
        f"沿开局继承链读取 {cov['pools']:,} 个非空人口池，共 {cov['residents']:,} 人。按正式分区重配人口、年龄和阶层。"
        "本次静态核算按经济单位合并池，未创建玩家和其他具名人物，未扣托管人口、迁移预留、救济或替代。"
        "宿主按本地市场合并，另按背景人口和可用比例缩放。两者的账户取整、成交和缺货可以不同。"
        "230 个市场和 422 家厂为任务给定的运行规模，本次未运行宿主复核。", "",
        refs(("formal_population/opening.rs", "fn opening_groups"), ("formal_population/demography.rs", "fn seed_opening_demography"),
             ("formal_population/social.rs", "fn market_classes"),
             ("formal_bootstrap/administration/markets.rs", "fn collect_population"),
             ("formal_bootstrap/economic_population.rs", "fn local_economic_inputs")), "",
        "## 2. 账户、购买顺序与负担能力", "",
        "市场结算设五个账户，没有独立贫民标签。已匹配的职业身份优先，余数按下表城乡权重累计分配。"
        "前四项各合计 100%，未分类承接残差。各类在同一市场共享人均原始篮子，生存系数均为 1。", "",
    ]
    table(lines, ["账户", "乡/城占比 %", "工资/经营盈余权重", "普通与富裕偏好", "富裕门槛", "储备天", "展示普通/改善"],
          [(f"{c['label']} ({k})", f"{c['rural_bp']/100:g}/{c['urban_bp']/100:g}",
            f"{c['wage_weight']:g}/{c['sales_weight']:g}", c["preference_bp"]/BP,
            f"{c['affluent_threshold_bp']/100:g}%", c["reserve_days"],
            "/".join(f"{v:g}" for v in c["display_factors"])) for k, c in classes.items()])
    lines += [
        "展示初值来自 household_class_factor。已有结算时展示会先除去该系数再套最近市场缩放。"
        "正式日结不叠乘展示初值。人口查询会按重劳动比例增加主粮、按部分宗教占比调整食物。"
        "可选 ConsumptionPreferences 支持文化、宗教、阶层标签。日结 market_household_inputs 传入 (1, 0)，未调用该偏好接口。", "",
        refs(("formal_population/households.rs", "fn market_household_inputs"),
             ("formal_population/households.rs", "fn household_needs_for"),
             ("formal_population/households.rs", "fn population_household_needs_with_social"),
             ("formal_population/needs.rs", "fn adjust"), ("formal_population/profiles.rs", "fn community_factor")), "",
        "具名人物另走个人生计结算。先吃自有或家庭共享存粮。玩家缺口留给本人决定，其他具名人物可先向当地企业购餐，"
        "再按个人钱包和现货报价买粮。候选为" + "、".join(row["name"] for row in goods.values() if row["named_food"])
        + "。此路径不套用五账户的成衣和燃料需求。", "",
        refs(("formal_step.rs", "self.settle_named_livelihood("), ("formal_livelihood.rs", "fn settle_named_livelihood"),
             ("formal_livelihood.rs", "fn obtain_staples")), "",
        "### 从需求量到有资金的订单", "",
        "1. 先扣救济。缺粮按可得热量替代，缺煤按 1 份煤换 2 份原木。阶层现金不足时再按单位热量成本换便宜食物。",
        "2. 以 B 表示生存账单，C 为扣预留后的现金，I 为已计入现金的当日收入。"
        "生存逐品先把数量向下取整至 0.001 目录单位，再把账单向上取整到分。"
        "可支配额为 E + floor((max(C−B,0)−E)/7)，其中 E=max(min(I,C)−B,0)。",
        "3. 以 m 表示可支配额/B，p 为偏好。普通系数约为 4mp/(1+m)。"
        "富裕系数约为 min(16, max(m−门槛,0)×p) × min(1, max(C−max(I,B),0)/(B×储备天))。"
        "生存未买齐时跳过富裕层。B 或 C 为零时两层均为零。",
        "4. 实际按万分点逐步截断。普通、富裕分别除以 max(0.5, 1+弹性×(现价/基价−1))，弹性为 0.65 和 1.2。"
        "先按可供热量的生存品、再按其余生存品、普通品、富裕品清算。按钱包和货架限额分配，成交才扣钱扣库。"
        "未满足的生存需求可以没有资金，普通和富裕品按已购和有资金的待成交量指导下一班生产。生存品仍可按实物需求安排自给生产。", "",
        refs(("formal_macro/local.rs", "fn substitute"), ("formal_macro/local.rs", "fn affordable_staples"),
             ("formal_macro/local.rs", "fn settle_class_purchases"), ("formal_household/demand.rs", "fn scale_bp"),
             ("formal_household/demand.rs", "fn clear(")), "",
        "### 每人每日基价成本与收入门槛", "",
        "金额均为分。生存篮子含六种地区主粮、豆类、植物油、盐、普通成衣和煤。"
        "肉、奶、鞋、棉布和煤油属于普通品。非商品木柴和蔬菜无目录报价，未计价。"
        "取整前按物理量计价，账单列按政体和账户逐品取整后除以该类总人数。全球各类均值差异来自人口分布和取整。", "",
    ]
    table(lines, ["账户", "人数", "取整前", "生存账单", "纯工资门槛", "纯盈余门槛", "现金不足单位", "富裕系数为零单位"],
          [(c["label"], f"{c['residents']:,}", fmt(c["before_rounding"]), fmt(c["basic_per_person"]),
            fmt(c["income_floor_wages_only"]), fmt(c["income_floor_sales_only"]),
            f"{c['short_units']}/{c['units']}" if c["units"] else "—",
            f"{c['affluent_zero_units']}/{c['units']}" if c["units"] else "—") for c in classes.values()])
    lines += [
        f"未分类无可观测分母。若按全体人口的地区和年龄构成赋予该账户，取整前同为 {national:.6f} 分/人/日。", "",
        "门槛表示无积蓄时，为使该类分到足额资金，整个经济单位需要达到的人均日净收入。"
        "各单位用该类人均账单乘以全体居民平均分配权重，再除以该类权重。表中按该类人数加权。"
        "纯工资下小农门槛最高，纯经营盈余下工人最高。低于相应本地门槛且无储蓄就买不齐原篮子。"
        "真实收入还受就业、销售、生产者现金和税收影响，源码没有固定阶层日薪可据以判定长期贫困。", "",
        "现金情景只用 open_local 分给居民的 1 天目录需求价值，按人口分摊，不加当日收入。"
        "gdp_pc_value 仅调节目录需求，不能直接当可花日薪。"
        f"取整前现金覆盖最低为{minimum['name']}的 {minimum['opening_cash_per_person']/minimum['basic_per_person']:.3f} 天。"
        "表中富裕系数为零的计数仅适用于此情景，正系数仍要通过存货、最低量和阶段预算约束。", "",
        refs(("formal_macro/local.rs", "fn open_local"), ("formal_macro.rs", "fn daily_demand"),
             ("formal_macro/local.rs", "let proprietor_income ="), ("formal_macro/local.rs", "let wages_by_class =")), "",
    ]
    sections(lines, data, fallback)
    return "\n".join(lines).rstrip() + "\n"


def recommendations():
    return [
        "P0 居民小额需求　按市场、阶层和商品保留不足一个毫单位的数量，累计够量后再下单。先覆盖成衣、盐等生存品。"
        "避免每天强制整件购买。",
        "P0 组织采购　复用基金权限、预留款、本地现货报价和支付回调。订单记录买方、地点、商品、数量及用途。"
        "支付成功后只扣一次库存，发放和活动耗用分别记账。现金救济保持独立。",
        "P0 工程用料　将预算拆成施工服务和材料，按已交付的水泥、钢材等限制进度。已购机器不得重复计费。",
        "P0 运输需求　用运单核销可交付服务，缺口反馈给货运生产。铁路扩容和更新按设备到货生效。"
        "货运配方已用煤时避免逐票再扣煤。",
        "P1 折旧与公有资产　分开登记设备账面价值、可用产能、维修欠账和产权。"
        "按实际使用累积维修需求，漏修影响可用产能。给行政办公单设预算，避免把财政代付认定成公有产权。",
    ]


def sections(lines, data, fallback):
    cov, units, goods = data["coverage"], data["polities"], data["goods"]
    profiles, classes = data["regional_profiles"], data["classes"]
    lines += [
        "## 3. 吃饭、穿衣、取暖和日用的实际权重", "",
        "下表给出可比较的购买系数。设基价、存货足、B=10,000 分、C=50,000 分、I=15,000 分，"
        "可支配额恰好等于 B，储备已满。系数作用于地区实物量，尚未按阶段预算限购。"
        "同一层逐品共用系数。未分类一列只显示参数。", "",
    ]
    groups = [
        ("六种主粮、豆类、油、盐", "survival"), ("普通成衣、煤", "survival"),
        ("肉、鱼、奶、黄油、罐藏食品、糖茶咖啡", "ordinary"),
        ("棉布、毛呢、皮革与普通鞋具", "ordinary"),
        ("煤油、肥皂、蜡烛与火柴、纸", "ordinary"),
        ("高档衣物、丝织品、可可、烟酒、雪茄、香水、珠宝、瓷器、玻璃、铜、电力", "affluent"),
    ]
    table(lines, ["商品组", "结算层", "工人", "小农", "受薪", "业主", "未分类"],
          [(label, tier, *(f"{c['scale_at_means_one'][tier]/BP:.4f}" for c in classes.values()))
           for label, tier in groups])
    zeros = [g for g, row in goods.items() if row["entry"] == "direct" and not row["catalogue_daily_per_million"]]
    example = units["cshapes_gw_610"]
    lines += [
        "- **无独立商品**　鸡蛋无目录项。鞋并入皮革与普通鞋具，蜡烛与火柴共用一项。木柴、蔬菜、生活用水与住房等无 commodity_id。",
        "- **仅替代**　小麦和原木设为生存层，初始篮子均为零。"
        "热量替代包含豆类和植物油。木柴的非市场需求不能直接折算为原木订单。",
        f"- **目录日需求为零但有居民需求**　{'、'.join(goods[g]['name'] for g in zeros)}。开局资金用目录需求，日结用地区篮子。",
        "- **地区零值**　华南、南亚、热带亚洲、北非的黑麦份额为零。电力仅在大西洋、欧洲大陆和北美的城市篮子中出现。"
        "按开局分区，只有" + "、".join(u["name"] for u in units.values()
            if any(profiles[p]["units_per_million"]["electricity_service"] for p in u["region_counts"])) + "有正基量。",
        f"- **取整归零**　{example['name']}的业主账户 {example['classes']['proprietor']['residents']} 人。"
        "成衣、黑麦和盐低于一个毫单位。即使有现金也会归零。"
        "JSON 的 lost_to_milli 记录初次取整消失的项，lost_to_scale 记录开局情景中再乘系数后消失的项。",
        "", "### 各地区的主粮热量份额和标准成本", "",
        f"地区按人口池根 ID 和地名匹配。{len(fallback)} 个经济单位、{sum(u['residents'] for u in fallback):,} 人使用 Other。"
        "清朝按池名中的北方地名区分南北。地区规则不能当作逐民族偏好。"
        "每成人当量的主粮预算为 1,480 千卡。表内主粮占比为城市百分比，乡村将面包份额的 15% 转给面粉。"
        "每人按一个成人当量计，乡/城成本为取整前分/人/日。", "",
    ]
    table(lines, ["地区", "面包", "面粉", "稻米", "玉米", "薯", "黑麦", "寒冷/市场燃料", "乡成本", "城成本"],
          [(region, *(f"{x*100:g}" for x in shares), "/".join(map(str, data["fuel"][region])),
            fmt(profiles[f"{region}.rural"]["basic_per_person"]), fmt(profiles[f"{region}.urban"]["basic_per_person"]))
           for region, shares in data["staple_shares"].items()])
    lines += [
        "人口年龄段 0–4、5–12、13–17、18–34、35–64、65 岁以上的当量依次为 "
        + "、".join(map(str, data["age_weights"])) + "，未知为 0.89。日质量项按成人当量，年件数按总人口除以 365。"
        "城市系数 1.25，乡村 0.85。煤按 (0.24+0.42×寒冷)×min(0.92,市场燃料×城乡系数) 千克，"
        "成衣每人每年 1.55+0.55×寒冷 件。", "",
        "鱼的系数在东亚和热带亚洲为 2.1，在华北、欧洲大陆和南亚为 0.55，其余为 1。"
        "乳品系数在东亚、热带亚洲和华南为 0.24，在大西洋、欧洲大陆和北美为 1.35，其余为 0.8。"
        "茶系数在东亚、华北、华南和南亚为 1.9，在拉美和地中海为 0.4，其余为 0.85。"
        "咖啡按 0.006×(1.5−0.44×茶系数) 千克。", "",
        refs(("formal_population/profiles.rs", "fn at("), ("formal_population/profiles.rs", "fn staples"),
             ("formal_population/households.rs", "fn regional_basket"),
             ("formal_population/households.rs", 'service("wood_fuel"')), "",
        "### 开局分区和年龄加权的实例", "",
    ]
    table(lines, ["经济单位", "食物含盐", "成衣", "煤", "生存合计", "开局现金/人"],
          [(u["name"], *(fmt(u["parts"][k]) for k in ("food", "clothing", "fuel")),
            fmt(u["basic_per_person"]), fmt(u["opening_cash_per_person"]))
           for u in (units[k] for k in ("qing_empire", "empire_of_japan", "cshapes_gw_850", "united_states_1900",
                                        "country_fra", "german_empire", "khedivate_of_egypt", "brazil_1900"))])
    lines += [
        "## 4. 企业、政府和组织的实际出口", "",
        f"目录有 {cov['recipes']} 条配方和 {cov['fixed_sites']} 个固定工业厂址。"
        "正式宿主还会按市场、资源、劳动和资金增设厂企，运行中可新增作坊和完工厂。"
        "下文厂址数只统计工业名录，配方数表示用途，均不代表当日生产。", "",
        f"AI 每 {data['review_days']} 天复核一次。第二期结束前缺少两期盈利记录。每单位日产能的维护用料按目录毫单位计，"
        + "、".join(f"{goods[g]['name']} {n}" for g, n in data["upkeep"].items()) + "。"
        f"货运配方对应 {cov['site_recipes']['freight_network']} 个固定站点，每批用 2 吨煤和 0.2 吨锯材产出 30 个百吨公里服务单位。"
        f"{cov['site_recipes']['railway_works']} 个固定厂址可产铁路设备。", "",
        f"社会名录有 {cov['civic']} 个组织，分布在 {cov['civic_units']} 个政体。"
        "其余政体在 JSON 中保留空计数。"
        f"历史事件有 {cov['procurement_options']} 个采购选项，买方为 {len(cov['event_buyers'])} 家商号。"
        + "、".join(f"{g['name']} {g['event_choices']} 项" for g in goods.values() if g["event_choices"]) + "。", "",
    ]
    table(lines, ["主体", "状态", "实际流向", "缺口或边界", "建议优先级"],
          [(f"{i}. {f['subject']}", f["status"], f["mechanism"], f["gap"], f["priority"])
           for i, f in enumerate(data["non_household"], 1)])
    lines += ["### #313 基金和优先补齐项", ""]
    kinds = cov["civic_by_kind"]
    table(lines, ["记录类型", "组织数", "现有出口", "建议先接的商品"],
          [("商会与辛迪加", kinds["Syndicate"], "会员基金可付服务费", "有会议或发布活动时购纸、照明用品"),
           ("财团", kinds["Conglomerate"], "会员基金，另有银行资本入口", "区分金融认购和日常耗材"),
           ("工会", kinds["LaborUnion"], "可解冻救济款付会员", "实物救济订单购粮或成衣，按领取量核销"),
           ("政党", kinds["PoliticalParty"], "基金转账和服务费", "按印刷活动购纸，缺货时缩减印量"),
           ("议会派系、秘密与地下组织", sum(kinds[k] for k in ("ParliamentaryFaction", "SecretSociety", "Underground")),
            "相同会员基金接口", "按已授权的具体活动采购")])
    lines += [
        *(f"{i}. {rec}" for i, rec in enumerate(data["recommendations"], 1)), "",
        "### 非居民路径的源码位置", "",
    ]
    lines += [f"{i}. {f['subject']}　" + "、".join(map(md_ref, f["source"]))
              for i, f in enumerate(data["non_household"], 1)]
    lines += [
        "", "## 5. 全目录逐品核对", "",
        "基量为 13 个地区 × 城乡标准篮子的最小至最大日量，按每百万名 18–34 岁居民计。"
        "仅替代项初值为零。配方列只数作为生产投入的配方。"
        "原料用途为零仍可能有维修、采购、事件或手动交易等出口。"
        "黄麻、天然橡胶、水泥和铁路设备均缺少自动居民入口和配方投入。", "",
    ]
    table(lines, ["目录 ID", "商品", "基价分/单位", "居民层", "标准基量/百万", "投入配方数", "对应固定厂址"],
          [(g, item["name"], f"{item['base_price']}/{item['unit']}",
            REPLACEMENTS.get(g, item["tier"] or "无"),
            "–".join(f"{q:.7g}" for q in dict.fromkeys(item["range_per_million"])),
            len(item["input_to"]), item["listed_sites_using"]) for g, item in goods.items()])
    lines += [
        "## 复算", "",
        "在仓库根目录用 Python 3.10 以上版本运行。只需标准库。", "",
        "~~~sh", "python -B tools/audit_1900_household_and_org_demand.py",
        "python -B -m unittest discover -s tools -p test_audit_1900_household_and_org_demand.py", "~~~", "",
        "输入包括 [商品和配方](../../data/alpha/commodity_market_1900.json)、"
        "[需求层和偏好](../../data/alpha/household_demand_1900.json)、"
        "[经济表](../../data/alpha/historical_world_economy_1900/countries_compact.json)、"
        "[人口清单](../../data/historical_population_1900/runtime-manifest.json)、"
        "[政体](../../data/world_map/historical/political_units_1900.json)、"
        "[人口对应表](../../data/world_map/historical/major_economy_polity_crosswalk_1900.json)、"
        "[厂址](../../data/world_map/historical/industrial_enterprises_1900.json)、"
        "[社会组织](../../data/world_map/historical/civic_organizations_1900.json)和"
        "[事件](../../data/world_map/historical/events_1900.json)。", "",
        "脚本读取 Rust 地区与阶层表，在 Python 复算开局静态量。结算公式和非居民路径按本基点人工核读。"
        "源码变更时需重新核读。未执行 Rust、存档或游戏日结，不推断运行时成交量。",
    ]


def reports(data):
    return json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n", render(data)


def main():
    data = build()
    for ext, content in zip((".json", ".md"), reports(data)):
        target = REPORT.with_suffix(ext)
        target.write_text(content, encoding="utf-8", newline="\n")
        print(target.relative_to(ROOT).as_posix())


if __name__ == "__main__":
    main()
