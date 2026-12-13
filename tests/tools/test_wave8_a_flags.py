import copy
import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools/world_data'))
import audit_wave8_a_flags as audit
sys.path.insert(0,str(ROOT/'tools/historical_data'))
import build_1900_entity_registry as entity_registry

class OpeningFlags(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.units={u['id']:u for u in audit.read(audit.HIST/'political_units_1900.json')['units']}
        cls.flags=audit.read(audit.HIST/'flags_1900.json')['records']

    def mapping(self,units,flags=None):
        directory=tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root=Path(directory.name)
        # Exercise stale dates from the shipped map alongside the actual catalogue.
        polities=[dict(id=u['id'],name_zh=u['name_zh'],
                       from_date=u.get('geometry_valid_from',u['valid_from']),to_date=u['valid_to']) for u in units]
        visuals=[dict(id=u['id'],visual='',flag=1) for u in units]
        (root/'world.json').write_text(json.dumps(dict(polities=polities)),encoding='utf-8')
        (root/'political-flags.json').write_text(json.dumps(dict(polities=visuals,sources={})),encoding='utf-8')
        return audit.mapping(root,units,self.flags if flags is None else flags)

    def test_all_bindings_and_source_hashes(self):
        units,flags=audit.catalogue()
        self.assertEqual(151,len(units))
        by_id={u['id']:u for u in units}
        for name in ('kingdom_of_bhutan','sweden_norway_union','austria_hungary'):
            self.assertEqual(by_id[name]['flag_id'],audit.ABSENT)
        self.assertEqual(by_id['cshapes_gw_572']['controller_id'],'south_african_republic')
        for name,key in {'qing_empire':'qing_1889','russian_empire':'russia_1896','german_empire':'german_empire_1867',
                         'empire_of_japan':'japan_1870','ottoman_empire':'ottoman_1844','khedivate_of_egypt':'egypt_1882',
                         'sultanate_of_brunei':'brunei_yellow_pre1906','dominion_of_canada':'canada_red_ensign_1892'}.items():
            self.assertEqual(by_id[name]['flag_id'],key)
        image_hash = flags[audit.UK]['asset_sha256']
        for unit in units:
            art = flags[unit['flag_id']]
            if unit['gwcode'] not in audit.BRITISH:
                self.assertNotEqual(art.get('asset_sha256'), image_hash, unit['id'])
        for name,key in [('ecuador_1860','Civil flag and ensign of Ecuador.svg'),('bulgaria_tricolour_1879','Flag of Bulgaria.svg')]:
            self.assertEqual(flags[name]['source_title'],'File:'+key)

    def test_opening_dates_do_not_replace_gis_observation_dates(self):
        units=[self.units[name] for name in ('cshapes_gw_522','cshapes_gw_531')]
        raw={f['id']:f for f in audit.read(audit.HIST/'cshapes_1900_snapshot.json')['features']}
        for unit in units:
            self.assertEqual(unit['valid_from'],'1900-01-01')
            self.assertEqual(unit['geometry_valid_from'],'1900-01-24')
            self.assertEqual(raw[unit['geometry_feature_id']]['valid_from'],'1900-01-24')
        rows=self.mapping(units)
        self.assertEqual([r['final_visual'] for r in rows],['france_tricolour_1794','italy_1861'])
        self.assertTrue(all(r['date_active'] and r['flag_valid'] for r in rows))
        audit.validate_opening_coverage([1,2],rows)

    def test_generator_keeps_corrected_opening_dates(self):
        snapshot=audit.read(audit.HIST/'cshapes_1900_snapshot.json')
        snapshot['features']=[f for f in snapshot['features'] if f['id'] in ('gw_522','gw_531')]
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);source=root/'snapshot.json';output=root/'units.json'
            source.write_text(json.dumps(snapshot),encoding='utf-8')
            with patch.object(entity_registry,'SNAPSHOT_PATH',source),patch.object(entity_registry,'OUTPUT_PATH',output),redirect_stdout(io.StringIO()):
                self.assertEqual(entity_registry.main(),0)
            for unit in audit.read(output)['units']:
                self.assertEqual(unit['valid_from'],'1900-01-01')
                self.assertEqual(unit['geometry_valid_from'],'1900-01-24')
                self.assertEqual(unit['geometry_valid_to'],unit['valid_to'])

    def test_covered_invalid_start_missing_or_expired_flag_fails(self):
        for defect in ('future_start','missing_flag','expired_flag'):
            with self.subTest(defect=defect):
                unit=copy.deepcopy(self.units['cshapes_gw_522'])
                flags=copy.deepcopy(self.flags)
                if defect=='future_start':unit['valid_from']='1900-01-24'
                elif defect=='missing_flag':unit['flag_id']='missing_flag'
                else:flags[unit['flag_id']]['valid_to']='1900-01-01'
                rows=self.mapping([unit],flags)
                self.assertEqual(rows[0]['status'],'unmapped')
                with self.assertRaisesRegex(ValueError,'cshapes_gw_522'):
                    audit.validate_opening_coverage([1],rows)

    def test_documented_absence_requires_nonblank_reason(self):
        unit=copy.deepcopy(self.units['austria_hungary'])
        owners=[1]
        audit.validate_opening_coverage(owners,self.mapping([unit]))
        unit['flag_absence_reason']='  \t '
        with self.assertRaisesRegex(ValueError,'explicit absence reason'):
            audit.validate_opening_coverage(owners,self.mapping([unit]))

    def test_uncovered_inactive_rows_are_not_invented_territory(self):
        unit=copy.deepcopy(self.units['cshapes_gw_522'])
        unit['valid_from']='1900-01-24'
        rows=self.mapping([unit])
        self.assertEqual(rows[0]['date_active'],0)
        self.assertEqual(rows[0]['status'],'unmapped')
        audit.validate_opening_coverage([0],rows)
        with self.assertRaisesRegex(ValueError,'unknown political slot 2'):
            audit.validate_opening_coverage([2],rows)

    def test_main_rejects_covered_unmapped_row_before_writing_reports(self):
        unit=copy.deepcopy(self.units['cshapes_gw_531'])
        unit['valid_from']='1900-01-24'
        rows=self.mapping([unit])
        owners=SimpleNamespace(flat=[1])
        with tempfile.TemporaryDirectory() as directory,patch.object(sys,'argv',['audit','--out',directory]),\
                patch.object(audit,'catalogue',return_value=([unit],self.flags)),\
                patch.object(audit,'mapping',return_value=rows),\
                patch.object(audit,'raster',return_value=(owners,None)),\
                patch.object(audit,'write_csv') as write_csv:
            with self.assertRaisesRegex(ValueError,'cshapes_gw_531'):
                audit.main()
            write_csv.assert_not_called()
