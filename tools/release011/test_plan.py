"""No game, compiler, network, real EXE, archive, number allocation or actual user data."""
import gzip, importlib.util, io, json, os, struct, tempfile, unittest
from unittest.mock import patch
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
 def test_audience_and_ledger_are_not_interchangeable(self):
  import hashlib
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp);notice=p/'Notice.txt';notice.write_bytes(b'Fixture notice.')
   data=p/'sample.wcb';data.write_bytes(b'fixture');rights=p/'rights.json'
   def check(audience,scope,decision,tamper=False,allow_public=None):
    o=m.Plan(NS(data=tmp,notices=tmp,rights=rights,audience=audience))
    o.register(data,'data/sample.wcb','city');o.calculate(True)
    ledger={'audience':scope,'groups':{'city':{'source':'fixture archive','license':'fixture only','reviewer':'fixture reviewer','notices':[notice.name],
      'decision':decision,'sha256':'0'*64 if tamper else o.groups['city']['sha256']}},'notices':{notice.name:hashlib.sha256(notice.read_bytes()).hexdigest()},
      'embedded_content_and_crate_licenses_reviewed':True,'geographic_source_restrictions_reviewed':True,'embedded_content_internal_use_reviewed':True,
      'geographic_sources_internal_use_reviewed':True,'public_distribution_authorized':scope=='redistribution' if allow_public is None else allow_public,'public_distribution_pending':'test only'}
    rights.write_text(json.dumps(ledger),encoding='utf-8');o.rights(True);return o.problems
   self.assertFalse(check('internal-test','internal-test','project-internal-test-approved'))
   self.assertFalse(check('redistribution','redistribution','redistribution-approved'))
   self.assertTrue(check('redistribution','internal-test','project-internal-test-approved'))
   self.assertTrue(check('internal-test','redistribution','redistribution-approved'))
   self.assertTrue(check('redistribution','redistribution','project-internal-test-approved'))
   self.assertTrue(check('internal-test','internal-test','project-internal-test-approved',True))
   self.assertTrue(check('redistribution','redistribution','redistribution-approved',allow_public=False))
   self.assertTrue(check('internal-test','internal-test','project-internal-test-approved',allow_public=True))
   self.assertIn('禁止公开',m.player_readme('Fixture',True).decode('utf-8-sig'))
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
 def test_fixed_paths_private(self):
  raw=[br'C:\Users\Example\one',br'Z:\Build\game',br'd:/pack/project',br'X:///other//project',br'E:\\repo\\asset',br'F:/',br'file:///H:/project/file',br'\\?\J:\dev\runtime',br'"Q:\u005cDevelopment\u005casset"',br'"\u004b\u003a\u002fbuild"',br'"Y:\/somewhere"',json.dumps({'x':r'V:\Build Tree\game'}).encode(), '/home//runner/data'.encode(),r'M:\data\one'.encode('utf-16-le')]
  for path in raw:
   with self.subTest(path=path):
    self.assertTrue(m.private_content(path))
    with self.assertRaises(ValueError):m.digest(io.BytesIO(path),scan=True)
 def test_normal_urls_and_relative_references(self):
  raw=['https://example.org/maps/a/file.json','https://example.org:8443/path/Z:/label','http://127.0.0.1:8040/x','ftp://data.example.org/archive.zip','git+https://example.org/path','https://example.org/redirect?url=https://data.example.org/','data/city-models/plan.json','./data/menu.png','assets\\fonts\\font.ttf','data\\\\fonts\\\\font.ttf','map:relative/path','Q:relative\\one','data:image/png;base64,AAAA','https:\\/\\/example.org\\/world.json','{"path":"data\\u005casset.png"}']
  for path in raw:
   for data in (path.encode(),json.dumps({'source':path}).encode()):
    with self.subTest(path=data):
     self.assertFalse(m.private_content(data))
     m.digest(io.BytesIO(data),scan=True)
 def test_private_stream_boundary_and_gzip(self):
  raw=b' '*(1024*1024-2)+br'P:\\project\\runtime'
  with self.assertRaises(ValueError):m.digest(io.BytesIO(raw),scan=True)
  with tempfile.TemporaryDirectory() as t:
   p=Path(t)/'ref.jsonl.gz'
   with gzip.open(p,'wb') as f:f.write(raw)
   o=m.Plan(NS(data=t));o.register(p,'data/ref.jsonl.gz','population')
   o.calculate(True)
   self.assertTrue(any('unsafe compressed reference text' in x for x in o.problems))
 def test_binary_private_tokens_not_noise(self):
  for path in (b'\0'+br'E:\dev\source.rs'+b'\0',b'\0'+r'R:\开发\复制'.encode('utf-8')+b'\0',r'Q:\dev\source'.encode('utf-16-le'),r'J:\other'.encode('utf-16-be'),b'\0'+br'Q:\u005cdev\u005csource'+b'\0'):
   with self.subTest(path=path),self.assertRaises(ValueError):m.digest(io.BytesIO(path),scan='binary')
  for data in (b'\x80C:/\x87O\x92\xab',b'\x85\\/R:',b'https://example.org/source\0',b'data/model.glb\x00'):
   with self.subTest(data=data):m.digest(io.BytesIO(data),scan='binary')
 def test_publish_second_link_failure(self):
  with tempfile.TemporaryDirectory() as t:
   t=Path(t);tmp,sh,target,side=(t/n for n in ('tmp','tmp.sha','final','final.sha'))
   tmp.write_bytes(b'synthetic marker');sh.write_bytes(b'synthetic checksum')
   real=os.link
   def second_link_fails(src,dest):
    if dest==side:raise OSError('synthetic failure')
    return real(src,dest)
   with patch.object(m.os,'link',side_effect=second_link_fails):
    with self.assertRaises(OSError):m.publish_archive(tmp,target,sh,side)
   self.assertFalse(target.exists());self.assertFalse(side.exists())
   self.assertEqual(tmp.read_bytes(),b'synthetic marker')
   self.assertEqual(sh.read_bytes(),b'synthetic checksum')
 def test_publish_existing_destination_protected(self):
  with tempfile.TemporaryDirectory() as t:
   t=Path(t);tmp,sh,target,side=(t/n for n in ('tmp','tmp.sha','final','final.sha'))
   tmp.write_bytes(b'marker');sh.write_bytes(b'checksum')
   side.write_bytes(b'prior checksum')
   with self.assertRaises(FileExistsError):m.publish_archive(tmp,target,sh,side)
   self.assertFalse(target.exists());self.assertEqual(side.read_bytes(),b'prior checksum')
   target.write_bytes(b'prior file')
   with self.assertRaises(FileExistsError):m.publish_archive(tmp,target,sh,side)
   self.assertEqual(target.read_bytes(),b'prior file');self.assertEqual(side.read_bytes(),b'prior checksum')
if __name__=='__main__':unittest.main()
