"""Audit direct 1900 opening coverage against the full political-unit snapshot."""

import argparse
import json
import re
import sys
from collections import Counter
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from validate_civic_organizations_1900 import fallback_districts

DATA = ROOT / "data/world_map/historical"
REPORT = "diplomacy_tech_civic_audit"
OPENING = "1900-01-01"
TOTAL = 151
GOV = "organization:gov_"
TIES = ("trade_agreement", "alliance", "suzerainty", "rivalry", "war")
FILES = (
    "political_units_1900", "diplomacy_1900", "tech_tree_1900",
    "civic_organizations_1900", "government_offices_1900", "admin_id_registry",
)


def load_inputs():
    return {name: json.loads((DATA / f"{name}.json").read_text(encoding="utf-8"))
            for name in FILES}


def roster(source):
    rows = source["units"]
    ids = [row["id"] for row in rows]
    if (source["unit_count"] != TOTAL or len(rows) != TOTAL
            or any(not isinstance(key, str) or not re.fullmatch("[a-z0-9_-]+", key) for key in ids)
            or len(set(ids)) != TOTAL):
        raise ValueError(f"Expected {TOTAL} distinct official polity IDs")
    units = {row["id"]: row for row in rows}
    opening = date.fromisoformat(OPENING)
    active = set()
    for key, row in units.items():
        start, end = map(date.fromisoformat, (row["valid_from"], row["valid_to"]))
        if start > end:
            raise ValueError(f"Invalid date range for {key}")
        if start <= opening <= end:
            active.add(key)
    # OpeningGovernments::load registers both kinds. Only independent states
    # have a state:... -> government binding via for_polity().
    sovereigns = {p for p in active if units[p]["relationship"] == "independent_state"}
    governments = sovereigns | {p for p in active if units[p]["relationship"] == "belligerent_state"}
    return units, active, sovereigns, governments


def coverage(ids):
    return {"covered_count": len(ids), "coverage_pct": round(100 * len(ids) / TOTAL, 2)}


def summary(units, covered, orphans, invalid):
    blanks = sorted(units.keys() - set(covered))
    return {
        **coverage(covered), "blank_count": len(blanks), "blank_ids": blanks,
        "orphan_count": len(orphans), "orphan_entries": orphans,
        "invalid_count": len(invalid), "invalid_entries": invalid,
    }


def government_error(owner, units, governments):
    if not isinstance(owner, str) or not owner.startswith(GOV):
        return "invalid_government_id"
    polity = owner[len(GOV):]
    if polity not in units:
        return "unknown_polity"
    if polity not in governments:
        return "unregistered_government"
    return None


def diplomacy(rows, units, active, governments):
    counts, pairs = Counter(), set()
    members = {tie: set() for tie in TIES}
    records = Counter()
    orphans, invalid, suzerainty = [], [], []
    for index, row in enumerate(rows):
        parties, tie = row.get("parties"), row.get("tie")
        entry = {"index": index, "tie": tie, "parties": parties}
        if not isinstance(parties, list) or len(parties) != 2 or tie not in TIES:
            invalid.append({**entry, "reason": "invalid_pair_or_tie"})
            continue
        errors = [{"party_index": i, "id": party, "reason": reason}
                  for i, party in enumerate(parties)
                  if (reason := government_error(party, units, governments))]
        if errors:
            orphans.append({**entry, "errors": errors})
            continue
        a, b = (party[len(GOV):] for party in parties)
        pair = tuple(sorted((a, b)))
        if a == b or pair in pairs:
            invalid.append({**entry, "reason": "self_pair" if a == b else "duplicate_pair"})
            continue
        pairs.add(pair)
        members[tie].update(pair)
        records[tie] += 1
        counts.update(pair)
        if tie == "suzerainty":
            suzerainty.append({"suzerain": a, "subject": b})

    treaties = members["trade_agreement"] | members["alliance"]
    core = treaties | members["suzerainty"]
    # Territorial control is a separate source. Never credit it as a bilateral tie.
    controllers = {p: units[p]["controller_id"] for p in active if units[p]["controller_id"]}
    control_ids = set(controllers) | set(controllers.values())
    if not control_ids <= active:
        raise ValueError("Opening controller outside the active roster")
    return {
        **summary(units, counts, orphans, invalid),
        "record_count": len(rows), "valid_count": len(pairs),
        "orphan_reference_count": sum(len(row["errors"]) for row in orphans),
        "by_tie": {t: {"record_count": records[t], **coverage(members[t])} for t in TIES},
        "suzerainty_pairs": suzerainty,
        "treaties": coverage(treaties),
        "treaties_or_suzerainty": coverage(core),
        "rivalry_or_war_only_ids": sorted(counts.keys() - core),
        "territorial_control": {
            "record_count": len(controllers), **coverage(control_ids),
            "with_treaties_or_suzerainty": coverage(core | control_ids),
            "with_any_relation": coverage(counts.keys() | control_ids),
            "neither_active_ids": sorted(active - control_ids - counts.keys()),
        },
    }, counts


def seed_error(seed, technologies):
    """Check the opening lists in the order used by TechnologyCatalog::load."""
    if not isinstance(seed, dict) or set(seed) != {"unlocked", "agenda"}:
        return "invalid_seed"
    if any(not isinstance(ids, list) or not all(isinstance(x, str) for x in ids)
           for ids in seed.values()):
        return "invalid_technology_list"
    known = set(seed["unlocked"])
    for key in seed["unlocked"]:
        tech = technologies.get(key)
        if not tech or tech["available_from"] > 1900 or not known.issuperset(tech["prerequisites"]):
            return f"invalid_unlock/{key}"
    for key in seed["agenda"]:
        tech = technologies.get(key)
        if not tech or key in known or not known.issuperset(tech["prerequisites"]):
            return f"invalid_agenda/{key}"
        known.add(key)
    return None


def technology(source, units, sovereigns, governments):
    seeds, orphans, invalid = {}, [], []
    opening = source["opening"]
    for owner, seed in sorted(opening.items()):
        if reason := government_error(owner, units, governments):
            orphans.append({"owner": owner, "reason": reason})
        elif reason := seed_error(seed, source["technologies"]):
            invalid.append({"owner": owner, "reason": reason})
        else:
            seeds[owner[len(GOV):]] = seed
    missing = {p for p in governments if GOV + p not in opening}
    unlocked = {p for p, seed in seeds.items() if seed["unlocked"]}
    return {
        **summary(units, seeds, orphans, invalid),
        "record_count": len(opening), "valid_count": len(seeds),
        "with_unlocks": coverage(unlocked),
        "empty_unlocked_ids": sorted(seeds.keys() - unlocked),
        "missing_government_seed_ids": sorted(missing),
        "missing_sovereign_seed_ids": sorted(missing & sovereigns),
        "default_research_ids": sorted(missing - sovereigns),
    }, seeds


def civic(rows, units, active, offices, districts):
    seats = {(g["polity"], g["seat"], g["district"]) for g in offices}
    # tools/validate_civic_organizations_1900.py uses a map-region ID for Oman.
    fallbacks = fallback_districts(ROOT, units, districts)
    counts, seen = Counter(), set()
    orphans, invalid = [], []
    for index, row in enumerate(rows):
        org, polity = row.get("id"), row.get("polity")
        entry = {"index": index, "id": org, "polity": polity}
        if not isinstance(polity, str) or polity not in units:
            orphans.append({**entry, "reason": "unknown_polity"})
            continue
        district, seat = row.get("district"), row.get("seat")
        fallback = fallbacks.get(polity)
        is_fallback = isinstance(district, str) and district.startswith("political_unit_fallback:")
        basis = "registered_polity_fallback" if is_fallback else "registered_administrative_region"
        if polity not in active:
            reason = "inactive_polity"
        elif not isinstance(org, str) or not re.fullmatch("organization:civic_[a-z0-9_-]+", org):
            reason = "invalid_organization_id"
        elif org in seen:
            reason = "duplicate_organization"
        elif not isinstance(district, str) or district not in districts:
            reason = "unknown_district"
        elif seat is not None and (polity, seat, district) not in seats:
            reason = "seat_polity_mismatch"
        elif (is_fallback and district != fallback) or row.get("district_basis") != basis:
            reason = "district_polity_mismatch"
        else:
            seen.add(org)
            counts[polity] += 1
            continue
        invalid.append({**entry, "reason": reason, "district": district, "seat": seat})
    histogram = Counter(counts[p] for p in units)
    return {
        **summary(units, counts, orphans, invalid),
        "record_count": len(rows), "valid_count": sum(counts.values()),
        "mapping_consistent": not orphans and not invalid,
        "distribution": {str(n): histogram[n] for n in sorted(histogram)},
    }, counts


def audit(inputs):
    source = inputs["political_units_1900"]
    units, active, sovereigns, governments = roster(source)
    relations = inputs["diplomacy_1900"]
    organizations = inputs["civic_organizations_1900"]
    if relations["date"] != OPENING or organizations["snapshot_date"] != OPENING:
        raise ValueError("Opening dates do not match 1900-01-01")
    dip, ties = diplomacy(relations["relations"], units, active, governments)
    tech, seeds = technology(inputs["tech_tree_1900"], units, sovereigns, governments)
    org, counts = civic(organizations["organizations"], units, active,
                        inputs["government_offices_1900"]["governments"], inputs["admin_id_registry"])
    for section, covered in ((dip, ties), (tech, seeds), (org, counts)):
        section["covered_sovereigns"] = len(sovereigns & covered.keys())
    details = {}
    for p, unit in sorted(units.items()):
        seed = seeds.get(p)
        details[p] = {
            "name_zh": unit["name_zh"], "relationship": unit["relationship"],
            "active": p in active, "controller_id": unit["controller_id"] or None,
            "diplomacy_records": ties[p],
            "tech_unlocked": len(set(seed["unlocked"])) if seed else None,
            "tech_agenda": len(seed["agenda"]) if seed else None,
            "civic_organizations": counts[p],
        }
    return {
        "schema_version": 1,
        "sources": [f"data/world_map/historical/{name}.json" for name in FILES]
                   + ["data/presentation/arabia_political_map_regions_1900.json"],
        "roster": {
            "snapshot_date": source["snapshot_date"], "opening_date": OPENING,
            "count": len(units), "active_count": len(active),
            "inactive_ids": sorted(units.keys() - active),
            "sovereign_count": len(sovereigns), "government_count": len(governments),
            "active_without_government_ids": sorted(active - governments),
        },
        "diplomacy": dip, "technology": tech, "civic": org,
        "all_three_blank_ids": sorted(units.keys() - ties.keys() - seeds.keys() - counts.keys()),
        "polities": details,
    }


def markdown(report):
    roster_info = report["roster"]
    dip, tech, org = (report[key] for key in ("diplomacy", "technology", "civic"))
    control = dip["territorial_control"]
    inactive = roster_info["inactive_ids"]
    no_gov = roster_info["active_without_government_ids"]
    sovereigns = roster_info["sovereign_count"]

    def names(ids):
        return "、".join(ids) or "无"

    def rate(section):
        return f"{section['covered_count']}/{TOTAL}（{section['coverage_pct']:.2f}%）"

    lines = [
        "# 1900 年开局外交、科技与公民组织审计",
        "",
        f"名册取自 {roster_info['snapshot_date']} 的 political_units_1900.json。"
        f"覆盖率统一以 {TOTAL} 个正式 ID 为分母。{OPENING} 有效 {roster_info['active_count']} 个。"
        f"开局登记政府 {roster_info['government_count']} 个，含 {sovereigns} 个独立政体的政府和交战方政府。",
        "",
        f"三项均无直接记录的政体共 {len(report['all_three_blank_ids'])} 个。"
        f"其中开局日不在有效期内的 ID 为 {names(inactive)}。"
        f"分项空白清单见 [JSON 报告]({REPORT}.json) 的 blank_ids，文末列出逐政体明细。",
        "",
        "| 数据 | 原始条数 | 覆盖 | 空白 | 孤儿条目 | 其他无效 | 独立政体覆盖 |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    sections = (("外交关系", dip), ("科技配置", tech), ("公民组织", org))
    for label, section in sections:
        lines.append(f"| {label} | {section['record_count']} | {rate(section)} | "
                     f"{section['blank_count']} | {section['orphan_count']} | "
                     f"{section['invalid_count']} | {section['covered_sovereigns']}/{sovereigns} |")
    lines += [
        "",
        "外交和科技按 organization:gov_ 加正式 ID 精确匹配开局登记政府。公民组织直接匹配 polity。"
        "未映射的引用按原始条目计孤儿。孤儿和其他无效条目均不计覆盖。",
        "",
        "## 外交（wave1_d_diplomacy）",
        "",
        "| 关系 | 条数 | 去重参与政体 |",
        "|---|---:|---:|",
    ]
    for tie, label in zip(TIES, ("通商协定", "同盟", "宗藩", "竞争", "战争")):
        stat = dip["by_tie"][tie]
        lines.append(f"| {label} | {stat['record_count']} | {rate(stat)} |")
    lines += [
        "",
        f"条约（通商、同盟）覆盖 {rate(dip['treaties'])}，加上宗藩后覆盖 "
        f"{rate(dip['treaties_or_suzerainty'])}。宗藩关系第一方为宗主。"
        f"只涉及竞争或战争的政体为 {names(dip['rivalry_or_war_only_ids'])}。",
        "",
        f"名册另有 {control['record_count']} 条开局有效的 controller_id 关系，"
        f"含殖民、保护和占领等，双方覆盖 {rate(control)}。与条约、宗藩合并覆盖 "
        f"{rate(control['with_treaties_or_suzerainty'])}，与全部外交记录合并覆盖 "
        f"{rate(control['with_any_relation'])}。两类记录皆无的开局有效政体为 "
        f"{names(control['neither_active_ids'])}。外交空白仅按双边表判定。",
        "",
        "## 科技（wave1_e_tech）",
        "",
        f"开局至少解锁一项科技的覆盖率为 {rate(tech['with_unlocks'])}。"
        f"解锁列表为空但已有配置的政体为 {names(tech['empty_unlocked_ids'])}。",
        "",
        "独立政体缺少配置会触发开局诊断。"
        f"缺项共 {len(tech['missing_sovereign_seed_ids'])} 个。"
        f"交战方缺项共 {len(tech['default_research_ids'])} 个（{names(tech['default_research_ids'])}），"
        "按政府 ID 查询研究资格时回退到空研究状态。",
        "",
        f"另有 {len(no_gov)} 个有效政体无登记政府，{len(inactive)} 个政体的有效期不含开局日。"
        "这两组没有独立科技配置。运输按控制方取加成时，不计作当地科技开局。",
        "",
        "## 公民组织（civic_organizations_1900）",
        "",
        f"{org['valid_count']}/{org['record_count']} 条通过政体映射检查。"
        "核对开局有效期、组织 ID 唯一性、登记地区、政府驻地和回退地区归属。"
        "按[公民组织校验规则](../tools/validate_civic_organizations_1900.py)解析回退地区。"
        "阿曼和特鲁西尔诸酋长国分别使用 political_map_region:oman 和 political_map_region:trucial。",
        "",
        "| 每个政体的组织数 | 政体数 |",
        "|---:|---:|",
    ]
    lines.extend(f"| {n} | {count} |" for n, count in org["distribution"].items())
    for label, section in sections:
        issues = section["orphan_entries"] + section["invalid_entries"]
        if issues:
            lines += ["", f"## {label}异常（下标从 0 开始）", ""]
            lines.extend("- " + json.dumps(e, ensure_ascii=False) for e in issues)
    lines += [
        "",
        "## 逐政体明细",
        "",
        "外交和组织列为有效记录数，0 表示空白。科技列为已解锁数 / 议程数，"
        "横线表示无有效配置。控制方仅列开局有效的名册关系。",
        "",
        "| 正式 ID | 名称 | 开局身份 | 控制方 | 外交 | 科技 | 组织 |",
        "|---|---|---|---|---:|---:|---:|",
    ]
    for p, row in report["polities"].items():
        role = row["relationship"] if row["active"] else "开局日不在有效期内"
        controller = row["controller_id"] if row["active"] and row["controller_id"] else "—"
        seed = "—" if row["tech_unlocked"] is None else f"{row['tech_unlocked']} / {row['tech_agenda']}"
        lines.append(f"| {p} | {row['name_zh']} | {role} | {controller} | "
                     f"{row['diplomacy_records']} | {seed} | {row['civic_organizations']} |")
    lines += [
        "",
        "## 数据与复算",
        "",
        "数据文件位于 data/world_map/historical/。加载口径取自 rust/strategic-host/src/ 下的 "
        "formal_bootstrap/historical_places.rs、formal_organization_registration/territory.rs、"
        "formal_organization_diplomacy.rs、formal_tech.rs 和 formal_organization_registration/civic.rs。",
        "",
        *(f"- [{Path(path).name}](../{path})" for path in report["sources"]),
        "",
        "在仓库根目录运行以下命令。",
        "",
        "```sh",
        "python -B scripts/audit_diplomacy_tech_civic.py",
        "python -B -m unittest discover -s tests -p test_diplomacy_tech_civic_audit.py",
        "```",
    ]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path, default=ROOT / "docs")
    output = parser.parse_args().output_dir
    report = audit(load_inputs())
    output.mkdir(parents=True, exist_ok=True)
    for ext, body in (("json", json.dumps(report, ensure_ascii=False, indent=2) + "\n"),
                      ("md", markdown(report))):
        (output / f"{REPORT}.{ext}").write_text(body, encoding="utf-8", newline="\n")
    for section in ("diplomacy", "technology", "civic"):
        result = report[section]
        print(f"{section} {result['covered_count']}/{TOTAL} ({result['coverage_pct']:.2f}%) "
              f"blank={result['blank_count']} orphan={result['orphan_count']} "
              f"invalid={result['invalid_count']}")


if __name__ == "__main__":
    main()
