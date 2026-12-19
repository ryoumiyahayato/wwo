"""Offline prologue place-name validation (unittest)."""
import json
from pathlib import Path
import re
import unittest


class ProloguePlaceNames(unittest.TestCase):
    def test_unique_key_and_display_name_is_not_a_machine_id(self):
        path = Path(__file__).resolve().parents[2] / "data/character/prologue/place-names-zh.json"

        def distinct(pairs):
            result = {}
            for key, value in pairs:
                self.assertNotIn(key, result)
                result[key] = value
            return result

        names = json.loads(path.read_text(encoding="utf8"), object_pairs_hook=distinct)
        self.assertGreaterEqual(len(names), 477)
        for key, display in names.items():
            with self.subTest(key=key):
                self.assertRegex(display, r"[\u3400-\u9fff]")
                self.assertNotRegex(display, r"(?i)[a-z0-9]+(?:_|:)[a-z0-9_]+")
