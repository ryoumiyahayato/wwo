"""No game, compiler, network, real EXE, archive, number allocation or actual user data."""
import importlib.util, json, struct, tempfile, unittest
from types import SimpleNamespace as NS
from pathlib import Path
spec=importlib.util.spec_from_file_location('prep',Path(__file__).with_name('prepare_windows_release.py'))
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class Tests(unittest.TestCase):
 def test_escape(self):
  for name in ('../x','x//a','/tmp/x','C:/x',r'x\a','.git/config','con.txt','NUL/1','com9.bin','a.','a '):
   with self.subTest(name=name),self.assertRaises(ValueError):m.safe_rel(name)
 def test_duplicate_entries(self):
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'one';p.write_text('1')
   o=m.Plan(NS(data=t));o.register(p,'one.wcb','city');o.register(p,'one.wcb','city')
   self.assertEqual(len(o.files),1)
   with self.assertRaises(ValueError):o.register(p,'ONE.wcb','city')
 def test_rights_change(self):
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'a';p.write_bytes(b'test');o=m.Plan(NS(data=t))
   o.register(p,'data/test.wcb','city');o.calculate(True);old=o.groups['city']['sha256']
   p.write_bytes(b'tested');o=m.Plan(NS(data=t));o.register(p,'data/test.wcb','city');o.calculate(True)
   self.assertNotEqual(old,o.groups['city']['sha256'])
 def test_manifest_missing(self):
  with tempfile.TemporaryDirectory() as t:
   o=m.Plan(NS(data=t,vehicle=None,gaez=None,gaez_policy=None));o.catalogue_groups()
   self.assertTrue(any('world.json' in s for s in o.problems));self.assertTrue(any('no selectable' in s for s in o.problems))
 def test_no_ambient_import(self):
  self.assertTrue(m.os_dll('kernel32.dll'));self.assertTrue(m.os_dll('api-ms-win-crt-heap-l1-1-0.dll'))
  self.assertFalse(m.os_dll('vcruntime140.dll'));self.assertFalse(m.os_dll('unrelated-extra.dll'))
 def test_pe_imports(self):
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'fixture.bin'; b=bytearray(0x800); b[:2]=b'MZ'; struct.pack_into('<I',b,60,0x80)
   pe=0x80;opt=pe+24;b[pe:pe+4]=b'PE\0\0';struct.pack_into('<HH',b,pe+4,0x8664,1)
   struct.pack_into('<H',b,pe+20,240);struct.pack_into('<H',b,opt,0x20b);struct.pack_into('<I',b,opt+60,512);struct.pack_into('<I',b,opt+108,16)
   sec=opt+240;struct.pack_into('<III',b,sec+12,0x1000,0x600,0x200)
   struct.pack_into('<II',b,opt+112+8,0x1000,40);struct.pack_into('<I',b,0x20c,0x1180)
   struct.pack_into('<II',b,opt+112+13*8,0x1080,64);struct.pack_into('<II',b,0x280,1,0x1190)
   b[0x380:0x38d]=b'kernel32.dll\0';b[0x390:0x3a1]=b'vcruntime140.dll\0';p.write_bytes(b)
   self.assertEqual(m.pe_dlls(p),['kernel32.dll','vcruntime140.dll'])
   b[pe+4]=0xaa;p.write_bytes(b)
   with self.assertRaises(ValueError):m.pe_dlls(p)
 def test_untrusted_links(self):
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'dest'; p.write_text('foo');q=p.with_name('sym')
   try:q.symlink_to(p)
   except OSError:self.skipTest('no symlink rights')
   with self.assertRaises(ValueError):m.regular(q)
 def test_duplicate_json(self):
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'x';p.write_text('{"a":1,"a":2}')
   with self.assertRaises(ValueError):m.unique_json(p)
 def test_live_assets_not_old_names(self):
  for x in ('formal-france-opening.json.z','land-layout.rgba.z','land-objects.json','galactic-chart.png','political-flags.png'):
   self.assertNotIn(x,m.BASE)
if __name__=='__main__':unittest.main()
