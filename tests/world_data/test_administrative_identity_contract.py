"""Fail-closed source admission checks for the historical French departments."""
import copy
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("admin_provenance", ROOT / "tools/provenance/generate_historical_provenance.py")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class AdministrativeIdentityContractTest(unittest.TestCase):
    def setUp(self):
        self.document = MODULE.read_json(MODULE.FRANCE_ADMIN_PATH)
        self.polities = {"country_fra"}
        self.places = {"place:paris", "place:versailles"}

    def validate(self, document):
        MODULE.validate_france_administrative_identity(document, self.polities, self.places)

    def test_admitted_identity_only(self):
        self.validate(self.document)
        expected_names = [
            "Seine", "Seine-et-Oise", "Eure", "Eure-et-Loir", "Oise", "Seine-et-Marne",
            "Ain", "Aisne", "Allier", "Alpes-Maritimes", "Ardèche", "Ardennes", "Ariège",
            "Aube", "Aude", "Aveyron", "Basses-Alpes", "Basses-Pyrénées", "Bouches-du-Rhône",
            "Calvados", "Cantal", "Charente", "Charente-Inférieure", "Cher", "Corrèze",
            "Corse", "Côte-d'Or", "Côtes-du-Nord", "Creuse", "Deux-Sèvres", "Dordogne",
            "Doubs", "Drôme", "Finistère", "Gard", "Gers", "Gironde", "Haute-Garonne",
            "Haute-Loire", "Haute-Marne", "Haute-Saône", "Haute-Savoie", "Haute-Vienne",
            "Hautes-Alpes", "Hautes-Pyrénées", "Hérault", "Ille-et-Vilaine", "Indre",
            "Indre-et-Loire", "Isère", "Jura", "Landes", "Loir-et-Cher", "Loire",
            "Loire-Inférieure", "Loiret", "Lot", "Lot-et-Garonne", "Lozère", "Maine-et-Loire",
            "Manche", "Marne", "Mayenne", "Meurthe-et-Moselle", "Meuse", "Morbihan", "Nièvre",
            "Nord", "Orne", "Pas-de-Calais", "Puy-de-Dôme", "Pyrénées-Orientales", "Rhône",
            "Saône-et-Loire", "Sarthe", "Savoie", "Seine-Inférieure", "Somme", "Tarn",
            "Tarn-et-Garonne", "Territoire-de-Belfort", "Var", "Vaucluse", "Vendée",
            "Vienne", "Vosges", "Yonne",
        ]
        self.assertEqual([row["historical_name"] for row in self.document["units"]], expected_names)

    def test_invalid_scope_references_and_duplicates_fail(self):
        variants = []
        for field, value in [("entity_id", "german_empire"), ("valid_to", "1899-01-01"), ("geometry_status", "ADMITTED"), ("membership_status", "COMPLETE")]:
            document = copy.deepcopy(self.document)
            document[field] = value
            variants.append(document)
        for field, value in [("capital_place_id", "admin_place:paris"), ("source_ids", ["unknown_source"]), ("polity_id", "state:missing"), ("level", True), ("members", ["territory_unit:x"]), ("geometry", {"type": "Polygon"})]:
            document = copy.deepcopy(self.document)
            document["units"][0][field] = value
            variants.append(document)
        document = copy.deepcopy(self.document)
        document["units"][1]["id"] = document["units"][0]["id"]
        variants.append(document)
        for document in variants:
            with self.subTest(document=document), self.assertRaises(MODULE.ProvenanceSourceContractError):
                self.validate(document)

    def test_generated_fact_is_bound_to_full_semantic_content(self):
        registry, catalog = MODULE.build()
        fact = next(row for row in catalog["facts"] if row["fact_id"] == "administrative_identity:france_administrative_identity_1900")
        self.assertEqual(fact["value"], self.document)
        self.assertEqual(fact["review_status"], "VERIFIED")
        source = next(row for row in registry["sources"] if row["source_id"] == fact["source_id"])
        self.assertEqual(source["access_metadata"]["geometry_admission"], "NONE")


if __name__ == "__main__":
    unittest.main()
