import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import audit_wave8_zh_cleanliness as audit


def write_json(root, path, value):
    target = root / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


def complete_fixture(root):
    """Small geometry-free fixtures still meet the independent roster floors."""
    groups = {name: {} for name in audit.MINIMUM_RECORDS}
    h = audit.HISTORICAL

    units = []
    for index in range(audit.MINIMUM_RECORDS["political_units"]):
        identity = f"polity_{index}"
        row = {"id": identity, "name_zh": f"政体{index}", "short_name_zh": f"国{index}",
               "status": "sovereign", "relationship": "independent_state",
               "capital": {"name": f"Original Capital {index}", "name_zh": f"首府{index}"}}
        units.append(row)
        groups["political_units"][identity] = {key: row[key] for key in ("name_zh", "short_name_zh")}
        groups["capitals"][identity] = {"name_zh": row["capital"]["name_zh"]}
    write_json(root, h + "political_units_1900.json", {"units": units})

    def simple(group, file, collection, key, fields):
        records = []
        for index in range(audit.MINIMUM_RECORDS[group]):
            identity = f"{group}_{index}"
            record = {key: identity}
            entry = {}
            for table_key, source_key in fields.items():
                value = f"中文{index}"
                record[source_key] = value
                entry[table_key] = value
            records.append(record)
            groups[group][identity] = entry
        write_json(root, file, {collection: records})
        return records

    simple("admin1", h + "global_admin2_1900.json", "regions", "id", {"name_zh": "name_zh"})
    historical = [f"历史政区{index}" for index in range(audit.MINIMUM_RECORDS["historical_admin1"])]
    write_json(root, h + "historical_admin1_1900.json", {"countries": [{"entity_id": "fixture", "units": historical}]})
    groups["historical_admin1"] = {"fixture::" + name: {"name_zh": name} for name in historical}
    simple("ports", "data/world_map/ports.json", "ports", "id", {"name_zh": "name"})
    simple("shipping_routes", "data/world_map/shipping_routes.json", "routes", "id", {"name_zh": "name"})

    people = []
    for index in range(audit.MINIMUM_RECORDS["people"] - 3):
        identity = f"person:fixture_{index}"
        people.append({"person": identity, "name": f"人物{index}", "title": "部长"})
        groups["people"][identity] = {"name_zh": f"人物{index}", "title_zh": "部长"}
    write_json(root, h + "government_offices_1900.json", {"governments": [{"members": people}]})
    embedded = "pub(super) const OPENING_OFFICES: &[OpeningOffice] = &[\n"
    for index in range(3):
        identity = f"person:embedded_{index}"
        embedded += ('    OpeningOffice {\n' + f'        person: "{identity}",\n'
                     + f'        name: "内嵌人物{index}",\n' + '        title: "首相",\n'
                     + '        organization_name: "政府名称不可覆盖人物名",\n' + '    },\n')
        groups["people"][identity] = {"name_zh": f"内嵌人物{index}", "title_zh": "首相"}
    embedded += "];\n"
    target = root / audit.OFFICES
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(embedded, encoding="utf-8")
    simple("enterprises", h + "industrial_enterprises_1900.json", "sites", "key",
           {"name_zh": "name", "site_name_zh": "site_name"})
    civic = simple("civic_organizations", h + "civic_organizations_1900.json", "organizations", "id",
                   {"name_zh": "name_zh"})
    for row in civic:
        row["location"] = {"name": "驻地"}
        row["ideology_tag"] = "liberal"
        row["entity_form"] = "organized_association"
        groups["civic_organizations"][row["id"]]["location_name_zh"] = "驻地"
        groups["civic_organizations"][row["id"]]["location_source_name"] = "Original Seat"
    write_json(root, h + "civic_organizations_1900.json", {"organizations": civic})

    commodities, recipes = [], []
    for group, records, key in (("commodities", commodities, "commodity_id"), ("recipes", recipes, "recipe_id")):
        for index in range(audit.MINIMUM_RECORDS[group]):
            identity = f"{group}_{index}"
            records.append({key: identity, "name_zh": f"商品配方{index}"})
            groups[group][identity] = {"name_zh": f"商品配方{index}"}
    write_json(root, "data/alpha/commodity_market_1900.json", {"commodities": commodities, "recipes": recipes})
    technologies = {}
    for index in range(audit.MINIMUM_RECORDS["technologies"]):
        identity = f"tech_{index}"
        technologies[identity] = {"name": f"科技{index}"}
        groups["technologies"][identity] = {"name_zh": f"科技{index}"}
    write_json(root, h + "tech_tree_1900.json", {"technologies": technologies})
    events = simple("events", h + "events_1900.json", "events", "id", {"title_zh": "title"})
    for row in events:
        row["options"] = [{"id": "choice", "label": "中文选项"}]
    write_json(root, h + "events_1900.json", {"events": events})

    compact = {"domestic_field_order": ["entity_id", "gateway_ports"], "domestic_rows": [],
               "maritime_field_order": ["corridor_id", "origin_port", "destination_port"], "maritime_rows": [],
               "river_field_order": ["corridor_id", "hubs"], "river_rows": [],
               "domestic_gateway_names_zh": [], "maritime_names_zh": [],
               "river_names_zh": [], "river_hub_names_zh": []}
    for index in range(audit.MINIMUM_RECORDS["transport_gateways"]):
        original = f"Gateway {index}"
        compact["domestic_rows"].append([f"polity_{index}", [original]])
        compact["domestic_gateway_names_zh"].append([f"门户{index}"])
        groups["transport_gateways"][f"polity_{index}::{original}"] = {"name_zh": f"门户{index}"}
    for index in range(audit.MINIMUM_RECORDS["maritime_corridors"]):
        identity = f"sea:{index}"
        compact["maritime_rows"].append([identity, "Origin", "Destination"])
        compact["maritime_names_zh"].append(f"航线{index}")
        groups["maritime_corridors"][identity] = {"name_zh": f"航线{index}"}
    for index in range(audit.MINIMUM_RECORDS["river_corridors"]):
        identity = f"river:{index}"
        count = 46 if index == 0 else 0
        originals = [f"Hub {hi}" for hi in range(count)]
        names = [f"枢纽{hi}" for hi in range(count)]
        compact["river_rows"].append([identity, originals])
        compact["river_names_zh"].append(f"河道{index}")
        compact["river_hub_names_zh"].append(names)
        groups["river_corridors"][identity] = {"name_zh": f"河道{index}"}
        for original, name in zip(originals, names):
            groups["river_hubs"][identity + "::" + original] = {"name_zh": name}
    write_json(root, audit.TRANSPORT, compact)

    sources, enums = {}, {}
    for domain, (file, declaration, kind, convention) in audit.ENUM_SOURCES.items():
        if kind == "enum":
            source = f"pub enum {declaration} {{ FirstEntry, SecondEntry {{ value: u32 }} }}\n"
            keys = ("first_entry", "second_entry") if convention == "snake" else ("FirstEntry", "SecondEntry")
        else:
            source = f"pub struct {declaration} {{ pub first_entry: u32, pub second_entry: u32 }}\n"
            keys = ("first_entry", "second_entry")
        sources[file] = sources.get(file, "") + source
        enums[domain] = {key: "中文枚举" for key in keys}
    for file, text in sources.items():
        target = root / file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
    for domain, (file, collection, field) in audit.DATA_ENUM_SOURCES.items():
        records = json.loads((root / file).read_text(encoding="utf-8"))[collection]
        enums[domain] = {row[field]: "中文类别" for row in records}
    write_json(root, audit.DISPLAY_NAMES, {"schema_version": 1, "entities": groups, "enums": enums})
    for file in audit.LONG_TAIL_FILES.values():
        write_json(root, file, {"units": []})
    write_json(root, h + "france_communes_1900/fixture.json", {"units": [
        {"id": name, "historical_name": name, "name_zh": name,
         "unit_type_name_zh": "市镇名录参考"} for name in ("Cologne", "Durban", "Montréal")
    ]})


class TextAndDeclarations(unittest.TestCase):
    def test_rejects_latin_mixed_text_and_empty_placeholders(self):
        for value in (None, "", "  ", "Paris", "巴黎 Paris", "Évry", "Москва", "パリ", "未翻译", ["中文"]):
            with self.subTest(value=value):
                self.assertFalse(audit.chinese_text(value))

    def test_scientific_designations_are_contextual(self):
        for value in ("X射线晶体结构分析", "福特推出 T 型车", "第一届会议", "圣约翰斯"):
            self.assertTrue(audit.chinese_text(value), value)
        for value in ("X公司", "T型组织", "中文 TRF-GIS", "Xray射线"):
            self.assertFalse(audit.chinese_text(value), value)

    def test_enum_parser_handles_attributes_payloads_and_comments(self):
        text = "enum Choice { #[default] First, // comment\n Second { x: u32, y: u32 }, Third(String), }"
        self.assertEqual(audit.rust_keys(text, "Choice", "enum", "snake"), ["first", "second", "third"])
        with self.assertRaises(ValueError):
            audit.rust_keys("enum Other {}", "Choice", "enum", "snake")

    def test_english_original_name_is_not_double_counted(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"name": "Paris", "name_zh": "巴黎"}, "fixture")
        self.assertEqual(auditor.display_fields, {"total": 1, "translated": 1})
        self.assertEqual(auditor.errors, [])

    def test_legal_chinese_fallback_and_empty_alias_are_counted_once(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"name": "中文名称", "name_zh": " "}, "fixture")
        self.assertEqual(auditor.display_fields, {"total": 1, "translated": 1})
        self.assertEqual(auditor.errors, [])

    def test_nonempty_bad_alias_does_not_hide_behind_chinese_fallback(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"name": "中文名称", "name_zh": "English"}, "fixture")
        self.assertEqual(auditor.display_fields, {"total": 1, "translated": 0})
        self.assertEqual(len(auditor.errors), 1)

    def test_display_arrays_visit_every_member_and_nested_array(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"labels_zh": ["中文", ["漏项 English", "另一项"]]}, "fixture")
        self.assertEqual(auditor.display_fields, {"total": 3, "translated": 2})
        self.assertEqual(auditor.errors[0]["path"], "labels_zh[1][0]")

    def test_localized_display_arrays_cannot_hide_omitted_original_entries(self):
        for translated, error_path in ((["译名甲"], "labels_zh"),
                                       ("译名甲", "labels_zh"),
                                       (["译名甲", ["译名乙"]], "labels_zh[1]")):
            with self.subTest(translated=translated):
                auditor = audit.Auditor(ROOT)
                auditor.scan_display({"labels": ["Original A", ["Original B", "Original C"]],
                                      "labels_zh": translated}, "fixture")
                self.assertEqual(len(auditor.errors), 1)
                self.assertEqual(auditor.errors[0]["path"], error_path)

    def test_aligned_localized_arrays_do_not_count_english_originals(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"labels": ["Original A", ["Original B", "Original C"]],
                              "labels_zh": ["译名甲", ["译名乙", "译名丙"]]}, "fixture")
        self.assertEqual(auditor.errors, [])
        self.assertEqual(auditor.display_fields, {"total": 3, "translated": 3})

    def test_source_exemptions_are_role_scoped(self):
        auditor = audit.Auditor(ROOT)
        auditor.scan_display({"source": {"title": "National Archives"}, "source_name_zh": "TRF-GIS",
                              "source_groups": [{"title": "Atlas of Historical County Boundaries"}],
                              "location_source_name": "Original Seat", "name_zh": "English"}, "fixture")
        self.assertEqual(auditor.display_fields, {"total": 1, "translated": 0})
        self.assertEqual(len(auditor.errors), 1)
        self.assertEqual(auditor.errors[0]["path"], "name_zh")

    def test_history_exemption_only_applies_to_sourced_technology_evidence(self):
        auditor = audit.Auditor(ROOT)
        evidence = {"technologies": {"fixture": {"history": "Farmall historical evidence", "source": "https://example.org"}}}
        auditor.scan_display(evidence, audit.HISTORICAL + "tech_tree_1900.json")
        self.assertEqual(auditor.errors, [])
        auditor.scan_display({"history": "Untranslated player-facing history"}, "fixture")
        self.assertEqual(len(auditor.errors), 1)
        self.assertEqual(auditor.errors[0]["path"], "history")


class ShippedDisplayData(unittest.TestCase):
    def test_repository_core_has_complete_consistent_chinese_display_data(self):
        # Main validation already discovers tests/tools. Keep the real data
        # contract exercised there as well as in the standalone --strict audit.
        report = audit.audit(ROOT)
        self.assertEqual(report["errors"], [])
        self.assertEqual(report["core"]["total"], report["core"]["translated"])


class CoreCoverage(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        complete_fixture(self.root)

    def read(self, file):
        return json.loads((self.root / file).read_text(encoding="utf-8"))

    def change(self, file, edit):
        document = self.read(file)
        edit(document)
        write_json(self.root, file, document)

    def errors(self):
        return audit.audit(self.root)["errors"]

    def test_complete_core_passes_while_long_tail_names_remain_original(self):
        report = audit.audit(self.root)
        self.assertEqual(report["errors"], [])
        self.assertEqual(report["core"]["total"], report["core"]["translated"])
        self.assertEqual(report["long_tail"]["original_names"], 3)
        self.assertFalse(report["long_tail"]["blocking"])
        self.assertEqual(report["core"]["groups"]["people"], {"total": 159, "translated": 159})
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(audit.main(["--root", str(self.root), "--strict"]), 0)

    def test_empty_root_fails_strict_instead_of_reporting_zero_of_zero(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(audit.main(["--root", directory, "--strict"]), 1)

    def test_missing_core_source_and_deleted_table_category_cannot_bypass(self):
        (self.root / (audit.HISTORICAL + "events_1900.json")).unlink()
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"].pop("events"))
        errors = self.errors()
        self.assertTrue(any("required input unavailable" in e["message"] for e in errors))
        self.assertTrue(any("at least 300" in e["message"] for e in errors))

    def test_truncated_roster_and_matching_table_deletion_still_fail(self):
        self.change(audit.HISTORICAL + "events_1900.json", lambda d: d["events"].pop())
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"]["events"].pop("events_299"))
        self.assertTrue(any("at least 300" in e["message"] for e in self.errors()))

    def test_duplicate_json_key_cannot_shadow_an_untranslated_value(self):
        path = self.root / audit.DISPLAY_NAMES
        path.write_text('{"schema_version": 1, "schema_version": 1}', encoding="utf-8")
        self.assertTrue(any("duplicate JSON key" in e["message"] for e in self.errors()))

    def test_malformed_core_collection_fails(self):
        self.change(audit.HISTORICAL + "global_admin2_1900.json", lambda d: d.update(regions={}))
        self.assertTrue(any("required collection" in e["message"] for e in self.errors()))

    def test_missing_or_mismatched_table_entry_is_a_failure(self):
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"]["ports"].pop("ports_0"))
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"]["ports"]["ports_1"].update(name_zh="另一港口"))
        errors = self.errors()
        self.assertTrue(any("missing entity translation" in e["message"] for e in errors))
        self.assertTrue(any("differs from the source" in e["message"] for e in errors))

    def test_duplicate_source_ids_fail_even_with_full_row_count(self):
        self.change("data/world_map/ports.json", lambda d: d["ports"][1].update(id="ports_0"))
        self.assertTrue(any("duplicate ports ID" in e["message"] for e in self.errors()))

    def test_missing_enum_member_and_runtime_declaration_fail(self):
        self.change(audit.DISPLAY_NAMES, lambda d: d["enums"]["crisis_kinds"].pop("FirstEntry"))
        file = audit.ENUM_SOURCES["ship_types"][0]
        (self.root / file).unlink()
        errors = self.errors()
        self.assertTrue(any(e["path"] == "enums.crisis_kinds.FirstEntry" for e in errors))
        self.assertTrue(any("required runtime declaration unavailable" in e["message"] for e in errors))

    def test_enum_labels_must_be_scalar_strings(self):
        self.change(audit.DISPLAY_NAMES, lambda d: d["enums"]["crisis_kinds"].update(FirstEntry=["中文数组"]))
        self.assertTrue(any("enum display label must be a Chinese string" in e["message"] for e in self.errors()))

    def test_data_enum_labels_cannot_be_omitted(self):
        missing = {"civic_ideologies": "liberal", "civic_entity_forms": "organized_association",
                   "polity_statuses": "sovereign", "polity_relationships": "independent_state"}
        def remove_labels(document):
            for domain, key in missing.items():
                document["enums"][domain].pop(key)
        self.change(audit.DISPLAY_NAMES, remove_labels)
        paths = {error["path"] for error in self.errors()}
        for domain, key in missing.items():
            self.assertIn(f"enums.{domain}.{key}", paths)

    def test_new_source_category_requires_a_translation_without_script_changes(self):
        self.change(audit.HISTORICAL + "civic_organizations_1900.json",
                    lambda d: d["organizations"][0].update(ideology_tag="new_ideology"))
        self.assertTrue(any(e["path"] == "enums.civic_ideologies.new_ideology" for e in self.errors()))

    def test_malformed_data_enum_source_fields_fail_without_crashing(self):
        self.change(audit.HISTORICAL + "civic_organizations_1900.json",
                    lambda d: d["organizations"][0].update(ideology_tag=["liberal"], entity_form=""))
        self.change(audit.HISTORICAL + "political_units_1900.json",
                    lambda d: d["units"][0].update(status=None, relationship=" independent_state "))
        paths = {e["path"] for e in self.errors() if "categorical display key" in e["message"]}
        self.assertEqual(paths, {"organizations[0].ideology_tag", "organizations[0].entity_form",
                                 "units[0].status", "units[0].relationship"})

    def test_shared_ideologies_keep_one_chinese_label(self):
        self.change(audit.HISTORICAL + "civic_organizations_1900.json",
                    lambda d: d["organizations"][0].update(ideology_tag="first_entry"))
        self.change(audit.DISPLAY_NAMES,
                    lambda d: d["enums"]["civic_ideologies"].update(first_entry="不同译名"))
        self.assertTrue(any("shared ideology" in e["message"] for e in self.errors()))

    def test_additional_display_arrays_in_translation_table_are_checked(self):
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"]["ports"]["ports_0"].update(aliases_zh=["中文", "English alias"]))
        errors = self.errors()
        self.assertEqual(len(errors), 1)
        self.assertEqual(errors[0]["path"], "entities.ports.ports_0.aliases_zh[1]")

    def test_dictionary_source_display_is_not_checked_twice(self):
        self.change(audit.HISTORICAL + "tech_tree_1900.json", lambda d: d["technologies"]["tech_0"].update(name="English"))
        errors = self.errors()
        source_errors = [e for e in errors if e["file"] == audit.HISTORICAL + "tech_tree_1900.json"]
        self.assertEqual(len(source_errors), 1)
        self.assertEqual(source_errors[0]["path"], "technologies.tech_0.name")

    def test_historical_admin_array_and_nested_event_labels_are_checked(self):
        file = audit.HISTORICAL + "historical_admin1_1900.json"
        self.change(file, lambda d: d["countries"][0]["units"].__setitem__(0, "Untranslated Province"))
        self.change(audit.HISTORICAL + "events_1900.json",
                    lambda d: d["events"][0]["options"][0].update(label="English choice"))
        errors = self.errors()
        self.assertTrue(any("units[0]" in e["path"] and "Untranslated" in e["message"] for e in errors))
        self.assertTrue(any(e["path"] == "events[0].options[0].label" for e in errors))

    def test_transport_parallel_arrays_cannot_omit_rows_or_ports(self):
        self.change(audit.TRANSPORT, lambda d: d["maritime_names_zh"].pop())
        self.change(audit.TRANSPORT, lambda d: d["domestic_gateway_names_zh"].__setitem__(0, []))
        errors = self.errors()
        self.assertTrue(any(e["path"] == "maritime_names_zh" for e in errors))
        self.assertTrue(any(e["path"] == "domestic_gateway_names_zh[0]" for e in errors))

    def test_gateway_cannot_drop_country_scope_even_if_table_is_rebuilt(self):
        self.change(audit.TRANSPORT, lambda d: d["domestic_rows"][0].__setitem__(0, ""))
        def remove_scope(document):
            entries = document["entities"]["transport_gateways"]
            entries["::Gateway 0"] = entries.pop("polity_0::Gateway 0")
        self.change(audit.DISPLAY_NAMES, remove_scope)
        self.assertTrue(any("scoped translation requires" in e["message"] for e in self.errors()))

    def test_long_tail_name_never_uses_unscoped_core_name_translation(self):
        # A translated core port does not translate an unrelated French commune.
        report = audit.audit(self.root)
        self.assertEqual(report["long_tail"]["groups"]["france_communes"],
                         {"total": 3, "translated": 0, "original_names": 3})
        data = self.read(audit.HISTORICAL + "france_communes_1900/fixture.json")
        self.assertEqual([r["name_zh"] for r in data["units"]], ["Cologne", "Durban", "Montréal"])

    def test_long_tail_fixed_type_label_remains_a_strict_requirement(self):
        file = audit.HISTORICAL + "france_communes_1900/fixture.json"
        self.change(file, lambda d: d["units"][0].update(unit_type_name_zh="Commune · 市镇名录参考"))
        report = audit.audit(self.root)
        self.assertEqual(len(report["errors"]), 1)
        self.assertEqual(report["errors"][0]["path"], "units[0].unit_type_name_zh")

    def test_json_cli_keeps_nonstrict_status_informational(self):
        self.change(audit.DISPLAY_NAMES, lambda d: d["entities"]["events"].pop("events_0"))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            result = audit.main(["--root", str(self.root), "--json"])
        self.assertEqual(result, 0)
        self.assertTrue(json.loads(output.getvalue())["errors"])
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(audit.main(["--root", str(self.root), "--strict"]), 1)


if __name__ == "__main__":
    unittest.main()
