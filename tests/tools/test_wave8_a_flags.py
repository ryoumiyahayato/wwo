import sys
import unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools/world_data'))
import audit_wave8_a_flags as audit

class OpeningFlags(unittest.TestCase):
    def test_all_bindings_and_source_hashes(self):
        units,flags=audit.catalogue()
        self.assertEqual(151,len(units))
        by_id={u['id']:u for u in units}
        for name in ('kingdom_of_bhutan','sweden_norway_union','austria_hungary'):
            self.assertEqual(by_id[name]['flag_id'],audit.ABSENT)
        self.assertEqual(by_id['cshapes_gw_572']['controller_id'],'')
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
