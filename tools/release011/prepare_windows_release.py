"""Plan or assemble an offline WWO 0.11 Windows game. No network/build/number allocation."""
import argparse
import collections
import ctypes
import gzip
import hashlib
import json
import os
import re
import stat
import sys
import struct
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

MAP = 'maps/regional-2026-11-14'
HYD = 'worldcrs84quad-15s-v2-hydrology'
POP = 'historical_population_1900'
CROPS = 'whe rye rcw rcd mze brl oat bck fml pml srg wpo csv spo yam soy chk pea phb ban cit cab tom rsd sfl grd sub suc tea cof alf cot tob rub'.split()
BASE = '''type.json type.png hud-art.json hud-art.png hud-type.json hud-type.png hud-geography.json map-symbols.json messages-en-r68.json economic-structure-r68.json menu-painting.png'''.split()
REFERENCE = '''cities_1900.jsonl.gz geography_1900.jsonl.gz population_1900.jsonl.gz demography_1900.jsonl.gz structure_coverage_1900.json sources.json collections/pop_traits/traits.jsonl collections/pop_traits/sources.json'''.split()
OS_DLL = set('advapi32 bcrypt bcryptprimitives cfgmgr32 comctl32 comdlg32 crypt32 d3d11 d3d12 dcomp dbghelp dnsapi dwmapi dwrite dxgi gdi32 gdi32full glu32 imm32 iphlpapi kernel32 kernelbase msvcrt ntdll ole32 oleaut32 opengl32 powrprof propsys psapi rpcrt4 runtimeobject sechost secur32 setupapi shcore shell32 shlwapi user32 userenv uxtheme version win32u windowscodecs winhttp winmm ws2_32 wsock32'.split())
LAUNCH = b'@echo off\r\nsetlocal DisableDelayedExpansion\r\nset "WWO_RUST_PROFILE=Release011"\r\nset "WWO_DATA_DIR=%~dp0data"\r\n"%~dp0wwo-map-lab.exe" --play --data "%~dp0data"\r\nexit /b %errorlevel%\r\n'
# A fixed drive root is not an acceptable portable resource reference, regardless
# of drive letter or directory name. Require a token boundary to distinguish
# HTTP(S)/other ordinary URI schemes and paths inside a URL or relative path.
WINDOWS_ROOT = rb'(?<![A-Za-z0-9_./\\-])(?:(?:file:[\\/]+)|(?:[\\/]+[.?][\\/]+))?[a-z]:[\\/]'
SENSITIVE = rb'/home/+(?:runner|agent)/+|-----BEGIN (?:[A-Z ]+ )?PRIVATE KEY-----|(?:ghp_|github_pat_)[A-Za-z0-9_]{25,}|AKIA[A-Z0-9]{16}'
PRIVATE = re.compile(WINDOWS_ROOT+rb'|'+SENSITIVE, re.I)
PRIVATE_BINARY = re.compile(rb'[a-z]:[\\/]+(?:users|programs[\\/]+WWO|actions-runner|a[\\/]+wwo)[\\/]+|'+SENSITIVE,re.I)
DRIVE_PREFIX = re.compile(WINDOWS_ROOT,re.I)
BINARY_STOP = re.compile(rb'[\x00-\x1f"<>:|?*]')
WIDE_STRINGS = (re.compile(rb'(?:[\x20-\x7e]\x00){3,}'),re.compile(rb'(?:\x00[\x20-\x7e]){3,}'))
# Also inspect escaped JSON text: escaped slash, drive, colon and other printable
# ASCII can hide a path from a byte-only matcher. This is pattern detection, not
# a substitute for provenance review of arbitrary binary/compressed contents.
JSON_ESCAPE = re.compile(rb'\\u00([0-7][0-9a-fA-F])|\\/')
def unescape_private(data):
    def unescape(match):
        g=match.group(1)
        return bytes((int(g,16),)) if g and 32<=int(g,16)<=126 else b'/' if g is None else match.group()
    return JSON_ESCAPE.sub(unescape,data)
def private_content(raw,binary=False,normalize=True):
    def text(data):
        return bool(PRIVATE.search(data) or (b'\\u00' in data or b'\\/' in data) and PRIVATE.search(unescape_private(data)))
    if not binary:
        return text(raw) or b'\0' in raw and text(raw.replace(b'\0',b''))
    # PE and PDF data are not ordinary text. Don't classify an arbitrary
    # occurrence of three drive-root bytes amid binary as a developer path.
    # Check known private prefixes, valid printable drive-path tokens, and
    # contiguous UTF16 string runs (never concatenate unrelated binary bytes).
    if PRIVATE_BINARY.search(raw):return True
    for match in DRIVE_PREFIX.finditer(raw):
        tail=raw[match.end():match.end()+256].lstrip(b'\\/')
        stop=BINARY_STOP.search(tail)
        if stop is None:continue
        try: token=tail[:stop.start()].decode('utf-8')
        except UnicodeDecodeError:continue
        before=raw[max(0,match.start()-1):match.start()]
        clean_boundary=not before or before in b'\x00\r\n"\''
        if token.isprintable() and (clean_boundary and tail[stop.start()]==0 or len(token)>=6 and ('\\' in token or '/' in token or tail[stop.start()]==0)):
            return True
    if b'\0' in raw:
        for parity,pattern in enumerate(WIDE_STRINGS):
            if any(text(m.group()[parity::2]) for m in pattern.finditer(raw)):return True
    # JSON-like escaped path strings can be embedded byte-for-byte.
    if normalize and (b'\\u00' in raw or b'\\/' in raw):
        decoded=unescape_private(raw)
        if decoded!=raw and private_content(decoded,True,False):return True
    return False
def encoded(obj):
    return (json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2)+'\n').encode('utf-8')
def safe_rel(s):
    if not isinstance(s,str) or not s or '\\' in s or ':' in s or s.startswith('/') or any(x in ('', '.', '..') or x.endswith(('.', ' ')) or not re.fullmatch('[A-Za-z0-9][A-Za-z0-9_.+-]*',x) or x.split('.')[0].upper() in {'CON','PRN','AUX','NUL',*[f'{a}{i}' for a in ('COM','LPT') for i in range(1,10)]} for x in s.split('/')):
        raise ValueError(f'invalid catalogue path: {s!r}')
    return s
def leaf(s,pattern):
    if not re.fullmatch(pattern,safe_rel(s)): raise ValueError(f'unexpected name: {s}')
    return s
def regular(p):
    p=Path(p).absolute()
    for q in [*reversed(p.parents),p]:
        st=q.lstat()
        if stat.S_ISLNK(st.st_mode) or getattr(st,'st_file_attributes',0)&0x400:
            raise ValueError(f'link/reparse not allowed: {q.name}')
    if not stat.S_ISREG(st.st_mode) or st.st_size==0: raise ValueError(f'not a nonempty file: {p.name}')
    return p
def unique_json(p):
    def pairs(its):
        d={}
        for k,v in its:
            if k in d: raise ValueError(f'duplicate JSON key: {k!r}')
            d[k]=v
        return d
    return json.loads(regular(p).read_text('utf-8-sig'),object_pairs_hook=pairs)
def digest(f,out=None,scan=False):
    h=hashlib.sha256(); n=0; carry=b''
    while b:=f.read(1024*1024):
        h.update(b); n+=len(b)
        if scan:
            raw=carry+b
            if private_content(raw,binary=scan=='binary'): raise ValueError('embedded developer path or credential pattern; omit or rebuild, do not redact binary')
            carry=raw[-512:]
        if out is not None: out.write(b)
    return h.hexdigest(),n
def pe_dlls(path):
    b=regular(path).read_bytes(); u=lambda off: struct.unpack_from('<I',b,off)[0]; h=lambda off: struct.unpack_from('<H',b,off)[0]
    pe=u(60); opt=pe+24
    if b[:2]!=b'MZ' or b[pe:pe+4]!=b'PE\0\0' or h(pe+4)!=0x8664 or h(opt)!=0x20b: raise ValueError('not Windows x64 PE32+')
    sec=opt+h(pe+20); ranges=[]
    for i in range(h(pe+6)):
        j=sec+40*i; ranges.append((u(j+12),u(j+16),u(j+20)))
    def off(rva):
        if rva<u(opt+60) and rva<len(b):return rva
        for va,size,raw in ranges:
            if va<=rva<va+size and raw+rva-va<len(b): return raw+rva-va
        raise ValueError('unmapped PE RVA')
    dlls=set()
    for slot,stride,nameoff in ((1,20,12),(13,32,4)):
        if slot>=u(opt+108):continue
        rva,size=struct.unpack_from('<II',b,opt+112+slot*8)
        if not rva:continue
        if size<stride: raise ValueError('invalid import directory')
        for k in range(min(4096,size//stride)):
            j=off(rva+k*stride); record=b[j:j+stride]
            if len(record)!=stride:raise ValueError('truncated PE import table')
            if not any(record):break
            if slot==13 and not u(j)&1: raise ValueError('legacy VA delay imports require manual validation')
            start=off(u(j+nameoff)); end=b.index(0,start,start+260); name=b[start:end].decode('ascii').lower()
            leaf(name,r'[a-z0-9_+.-]+\.dll');dlls.add(name)
        else: raise ValueError('unterminated import table')
    return sorted(dlls)
def os_dll(n):
    return n[:-4] in OS_DLL or re.fullmatch(r'(api|ext)-ms-win-[a-z0-9-]+\.dll',n) is not None
def version_info(p):
    if os.name!='nt':raise ValueError('formal game VERSIONINFO verification requires Windows (does not start EXE)')
    ver=ctypes.windll.version
    name=ctypes.c_wchar_p(str(p)); dummy=ctypes.c_uint32()
    size=ver.GetFileVersionInfoSizeW(name,ctypes.byref(dummy)); buf=ctypes.create_string_buffer(size)
    if not size or not ver.GetFileVersionInfoW(name,0,size,buf):raise ValueError('missing Windows version resource')
    def query(s):
        val=ctypes.c_void_p(); n=ctypes.c_uint()
        if not ver.VerQueryValueW(buf,ctypes.c_wchar_p(s),ctypes.byref(val),ctypes.byref(n)):raise ValueError('missing VERSIONINFO '+s)
        return val,n.value
    v,n=query('\\')
    if n<52:raise ValueError('truncated VERSIONINFO')
    ints=struct.unpack('<13I',ctypes.string_at(v,52))
    if ints[0]!=0xfeef04bd:raise ValueError('bad VERSIONINFO')
    num=(ints[4]>>16,ints[4]&65535,ints[5]>>16,ints[5]&65535)
    val,_=query('\\StringFileInfo\\040904B0\\ProductVersion')
    return num,ctypes.wstring_at(val)

class Plan:
    def __init__(self,a):
        self.a=a; self.root=Path(a.data); self.files={}; self.case={}; self.problems=[]; self.rows=[];self.groups={};self.imports={}
    def register(self,p,z,g,required=True):
        z=safe_rel(z);p=Path(p).absolute()
        if z.casefold() in self.case:
            old=self.case[z.casefold()]
            if old!=z or self.files[old]!=(p,g):raise ValueError(f'conflicting package entry: {z}')
            return
        try:p=regular(p)
        except FileNotFoundError:
            if required:self.problems.append('missing: '+z)
            return
        self.case[z.casefold()]=z;self.files[z]=(p,g)
    def data(self,n,g,src=None):
        n=safe_rel(n); self.register(src or self.root/n,'data/'+n,g)
    def catalogue(self,n,g):
        self.data(n,g); return unique_json(self.root/n)
    def catalogue_groups(self):
        for n in BASE: self.data(n,'menu-art' if n=='menu-painting.png' else 'ui-opening')
        for n in ('terrain_albedo_height.png','terrain_normal_rough_ao.png','ocean_surface.png','ATTRIBUTION-CC0.md','manifest.json'): self.data('materials/'+n,'materials')
        for n in ['index.json','river-topology.u32','water-geometry.qwg','hydrology-color.qhw','river-centrelines.qhl','landscape-cover-v2.qsc','terrain-detail-v1.qdt',*[f'{i}.qpk' for i in range(8)]]: self.data(HYD+'/'+n,'terrain')
        selections={'map':self.map,'cities':self.cities,'overlays':self.overlays,'paintings':self.paintings,'population':self.population}
        for g,fn in selections.items():
            try:fn()
            except (OSError,ValueError,KeyError,TypeError) as e:self.problems.append(f'{g} catalogue: {e}')
        self.data('models/kestrel_scout.glb','battle-model',Path(self.a.vehicle) if self.a.vehicle else None)
        policy=unique_json(self.a.gaez_policy) if self.a.gaez_policy else {}
        available=set(); expected={f'{c}-{s}' for c in CROPS for s in 'rg'}
        if set(policy)-expected: self.problems.append('unknown GAEZ code in approved coverage')
        if not policy:self.problems.append('missing sourced GAEZ coverage decision (34 named crops, two potential bands each)')
        for key in sorted(expected):
            n='resource-geography/gaez-v4/'+key+'.u8.z'; p=Path(self.a.gaez)/Path(n).name if self.a.gaez else self.root/n
            chosen=policy.get(key,{})
            if not isinstance(chosen,dict):raise ValueError('invalid GAEZ decision')
            if p.exists():
                self.data(n,'gaez',p); available.add(key)
                if policy and chosen.get('status')!='include':self.problems.append('unapproved existing GAEZ band: '+key)
            elif policy and not (chosen.get('status')=='upstream-unavailable' and chosen.get('source')):
                self.problems.append('missing or unverified GAEZ band: '+key)
        if any(k.endswith('-g') and k[:-1]+'r' not in available for k in available):self.problems.append('irrigated band without selectable rainfed counterpart')
        if not any(k.endswith('-r') for k in available): self.problems.append('no selectable rainfed GAEZ band; crop suitability feature absent')
    def map(self):
        world=self.catalogue(MAP+'/world.json','regional-map'); tiles=world['tiles']
        names=[leaf(i['path'],r'(?:tiles/)?[A-Za-z0-9_+-]+\.wcm') for i in tiles]
        if world.get('map_release')!=MAP.split('/')[1] or len(set(names))!=638 or len(names)!=638 or names[0]!='world.wcm' or sum(x.startswith('tiles/r68-surface-') for x in names)!=282:raise ValueError('wrong formal map inventory/version')
        for n in [*names,'political-flags.json','political-flags-hd.png.wwo','galactic-chart.png.wwo']:self.data(MAP+'/'+n,'regional-map')
    def cities(self):
        c=self.catalogue('city-models/catalogue.json','city-models')
        if c.get('version') not in ('wwo-city-models-v1','wwo-city-models-v2') or not c['cities']:raise ValueError('empty/unknown city catalogue')
        count=0
        for city in c['cities']:
            if city.get('plan'):self.data('city-models/'+leaf(city['plan'],r'[\w+-]+\.geojson'),'city-models')
            for t in city['tiles']:
                self.data('city-models/'+leaf(t['file'],r'[\w+-]+\.wcb'),'city-models');count+=1
        if not count:raise ValueError('empty building tile inventory')
    def overlays(self):
        tiles=self.catalogue('city-overlays/catalogue.json','city-overlays')['tiles']
        if not tiles:raise ValueError('empty city overlay catalogue')
        for t in tiles:self.data('city-overlays/'+leaf(t['path'],r'[\w+-]+\.wcm'),'city-overlays')
    def paintings(self):
        works=self.catalogue('menu-themes/catalogue.json','menu-art')
        if not works:raise ValueError('empty theme catalogue')
        for w in works:
            k=leaf(w['id'],r'[a-z0-9-]+')
            if k!='paris-rain':self.data('menu-themes/'+k+'.png','menu-art')
    def population(self):
        c=self.catalogue(POP+'/runtime-manifest.json','population')
        if c['format_version']!=1 or not all(str(c[k]) in c['versions'] for k in ('current_version','market_calibration_version')):raise ValueError('wrong population version')
        for entry in c['versions'].values():
            if not entry.get('opening') or set(entry)-{'opening','demography','social'}:raise ValueError('unexpected population manifest entry')
            for n in filter(None,entry.values()):self.data(POP+'/'+leaf(n,r'[A-Za-z0-9_+-]+\.json'),'population')
        for n in REFERENCE:self.data(POP+'/'+n,'population')
    def executable(self):
        if not self.a.game:
            self.problems.append('no separately authorized 0.11 Release binary');return
        path=regular(self.a.game)
        self.register(path,'wwo-map-lab.exe','release-binary')
        try:
            num,label=version_info(path)
            if num!=(0,11,0,self.a.number) or label!=f'WWO 1900 — 0.11 · Build {self.a.number:03}':
                self.problems.append('binary VERSIONINFO is not the requested official release')
        except (OSError,ValueError) as e:self.problems.append(str(e))
        pending=[('wwo-map-lab.exe',path)]; visited=set()
        while pending:
            z,p=pending.pop()
            if z in visited:continue
            visited.add(z)
            try:dep=pe_dlls(p)
            except (ValueError,struct.error,IndexError) as e:
                self.problems.append(f'{z}: invalid import metadata ({e})');continue
            self.imports[z]=dep
            for n in dep:
                if os_dll(n):continue
                if not self.a.dlls:self.problems.append('requires explicit redistributable DLL source: '+n);continue
                src=Path(self.a.dlls)/n
                self.register(src,n,'redistributables')
                if n in self.files:pending.append((n,self.files[n][0]))
    def calculate(self,full):
        groups=collections.defaultdict(list)
        for z,(p,g) in sorted(self.files.items()):
            row={'path':z,'group':g,'bytes':p.stat().st_size}
            if full:
                try:
                    with p.open('rb') as f:
                        row['sha256'],n=digest(f,scan='binary' if z.endswith(('.exe','.dll')) else z.endswith(('.json','.geojson','.jsonl','.txt','.md','.csv')))
                    if n!=row['bytes']:raise ValueError('size changed during review')
                    if z.endswith('.jsonl.gz'):
                        # Independently check decoded text, not only compressed bytes or filename.
                        with gzip.open(p,'rb') as inp:
                            c=b''; consumed=0
                            while chunk:=inp.read(1024*1024):
                                consumed+=len(chunk)
                                if consumed>2**31 or private_content(c+chunk):raise ValueError('unsafe compressed reference text')
                                c=chunk[-512:]
                except (OSError,ValueError) as e:
                    self.problems.append(f'{z}: {e}');continue
            groups[g].append(row);self.rows.append(row)
        self.groups={g:{'files':len(rows),'bytes':sum(r['bytes'] for r in rows),
          'sha256':hashlib.sha256(b''.join((r.get('sha256','')+'  '+r['path']+'\n').encode('utf-8') for r in rows)).hexdigest() if full else None} for g,rows in sorted(groups.items())}
    def rights(self,full):
        if not self.a.rights:self.problems.append('no release redistribution review/notice ledger');return
        r=unique_json(self.a.rights)
        if not full:self.problems.append('use --hash to verify rights snapshot');return
        licence_files=r.get('notices',{})
        if not licence_files:self.problems.append('no reviewed distributable notices')
        if not self.a.notices and licence_files:self.problems.append('supply notice directory');return
        for n,h in licence_files.items():
            leaf(n,r'[\w.+-]+\.(?:txt|md|pdf)')
            if not re.fullmatch('[0-9a-f]{64}',h):raise ValueError('invalid approved notice hash')
            p=Path(self.a.notices)/n; self.register(p,'licenses/'+n,'notices')
            if ('licenses/'+n) in self.files:
                with p.open('rb') as f:actual,length=digest(f,scan='binary' if n.endswith('.pdf') else True)
                if actual!=h:self.problems.append('notice hash mismatch: '+n)
                self.rows.append({'path':'licenses/'+n,'group':'notices','bytes':length,'sha256':actual})
        decisions=r.get('groups',{})
        for g,info in self.groups.items():
            d=decisions.get(g,{})
            if d.get('decision')!='redistribution-approved' or not d.get('source') or not d.get('license') or not d.get('reviewer') or d.get('sha256')!=info['sha256'] or not isinstance(d.get('notices'),list) or not all(n in licence_files for n in d['notices']):
                self.problems.append('rights or digest not verified for group: '+g)
        if r.get('embedded_content_and_crate_licenses_reviewed') is not True or r.get('geographic_source_restrictions_reviewed') is not True:
            self.problems.append('embedded assets, libraries and underlying geographical licences require explicit review')
    def identity(self):
        if not self.a.receipt or not self.a.binary_sha256 or not self.a.source_sha:
            self.problems.append('missing independent release build receipt, verified binary SHA-256 or source SHA');return {}
        meta=unique_json(self.a.receipt)
        product=f'WWO 1900 — 0.11 · Build {self.a.number:03}'
        if not (re.fullmatch('[0-9a-f]{40}',self.a.source_sha) and meta.get('commit')==self.a.source_sha and meta.get('channel')=='release' and meta.get('version')=='0.11' and meta.get('label')==product and str(meta.get('build'))==f'{self.a.number:03}' and re.fullmatch(r'\d+-\d+',str(meta.get('run','')))):
            self.problems.append('build receipt is not for this numbered, identified Release')
        actual=next((r.get('sha256') for r in self.rows if r['path']=='wwo-map-lab.exe'),None)
        if not re.fullmatch('[0-9a-f]{64}',self.a.binary_sha256) or actual!=self.a.binary_sha256:
            self.problems.append('binary differs from independently verified formal artifact digest or --hash missing')
        if 'wwo-map-lab.exe' in self.files and re.fullmatch('[0-9a-f]{40}',self.a.source_sha):
            marker=f'{self.a.number}|{self.a.source_sha}|clean|release'.encode('ascii')
            import mmap
            with self.files['wwo-map-lab.exe'][0].open('rb') as binary, mmap.mmap(binary.fileno(),0,access=mmap.ACCESS_READ) as raw:
                if raw.find(marker)<0:self.problems.append('formal embedded identity does not match receipt/source')
        return {k:meta[k] for k in ('label','version','channel','commit','build','run') if k in meta}
    def report(self):
        by=collections.defaultdict(list)
        for row in self.rows:
            if row.get('sha256'):by[row['sha256']].append(row['path'])
        return {'files':self.rows,'groups':self.groups,'input_bytes':sum(r['bytes'] for r in self.rows),
                'identical_content':[v for v in by.values() if len(v)>1],
                'pe_imports_including_delay':self.imports,'blockers':self.problems}
def publish_archive(tmp,target,sh,side):
    # The two file names cannot be published as one filesystem operation. If
    # the second link fails, remove only link(s) to our verified staging files.
    # Never remove an independently created checksum or unrelated destination.
    try:
        os.link(tmp,target)
        os.link(sh,side)
    except BaseException:
        for original,published in ((sh,side),(tmp,target)):
            try:
                if os.path.samestat(original.stat(),published.lstat()):
                    published.unlink()
            except FileNotFoundError:
                pass
        raise

def write_archive(plan,a,meta):
    if plan.problems:raise ValueError('blocked plan cannot produce an archive')
    out=Path(a.output);out.mkdir(exist_ok=True,parents=True)
    name=f'WWO-0.11-Build{a.number:03}-Windows-x64.zip'
    target=out/name; side=out/(name+'.sha256')
    if target.exists() or side.exists():raise ValueError('output already exists; refusing to overwrite')
    generated={'Play-WWO.cmd':LAUNCH,'build.json':encoded(meta),'README-START.txt':('运行 Play-WWO.cmd。程序使用本包 data；个人存档在当前用户的本地应用数据目录 Release011 档案中，不在发行包内。需要 Windows x64 和支持 Vulkan 的显卡驱动。\r\n').encode('utf-8-sig')}
    rows={r['path']:r for r in plan.rows}
    for z,b in generated.items():rows[z]={'path':z,'bytes':len(b),'sha256':hashlib.sha256(b).hexdigest(),'group':'release-metadata'}
    manifest=encoded({'files':[rows[z] for z in sorted(rows)]})
    generated['MANIFEST.json']=manifest
    sums={z:r['sha256'] for z,r in rows.items()};sums['MANIFEST.json']=hashlib.sha256(manifest).hexdigest()
    generated['SHA256SUMS.txt']=''.join(h+'  '+z+'\n' for z,h in sorted(sums.items())).encode('utf-8')
    sums['SHA256SUMS.txt']=hashlib.sha256(generated['SHA256SUMS.txt']).hexdigest()
    with tempfile.TemporaryDirectory(dir=out,prefix='.wwo-stage-') as temp:
        tmp=Path(temp)/name
        with zipfile.ZipFile(tmp,'x',zipfile.ZIP_DEFLATED,allowZip64=True,compresslevel=6) as arc:
            for z,(p,g) in sorted(plan.files.items()):
                regular(p)
                with p.open('rb') as src,arc.open(z,'w',force_zip64=True) as dest:
                    h,n=digest(src,dest)
                if (h,n)!=(rows[z]['sha256'],rows[z]['bytes']):raise ValueError(f'input changed since review: {z}')
            for z,b in generated.items():arc.writestr(z,b)
        with zipfile.ZipFile(tmp) as arc:
            if set(arc.namelist())!=set(sums) or len(arc.infolist())!=len(sums):raise ValueError('ZIP member mismatch')
            for z,h in sums.items():
                with arc.open(z) as data:
                    if digest(data)[0]!=h:raise ValueError('ZIP read-back failed: '+z)
        with tmp.open('rb') as f:h,n=digest(f)
        # Hard links publish verified bytes without overwriting, renumbering or a second multi-GiB copy.
        # Requires an NTFS/filesystem supporting hard links on the build/output host, not the player host.
        sh=Path(temp)/(name+'.sha256');sh.write_text(h+'  '+name+'\n',encoding='ascii')
        publish_archive(tmp,target,sh,side)
        print(f'Verified ZIP: {name}, {n} bytes, SHA-256 {h}')
        if n>=2**31:print('Delivery warning: single GitHub Release asset cannot hold this ZIP. Do not publish a truncated package.',file=sys.stderr)
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('mode',choices=['plan','pack']);p.add_argument('--data',required=True)
    p.add_argument('--game');p.add_argument('--number',type=int,default=1);p.add_argument('--receipt')
    p.add_argument('--source-sha');p.add_argument('--binary-sha256');p.add_argument('--dlls')
    p.add_argument('--vehicle');p.add_argument('--gaez');p.add_argument('--gaez-policy');p.add_argument('--rights');p.add_argument('--notices')
    p.add_argument('--hash',action='store_true');p.add_argument('--report');p.add_argument('--output')
    a=p.parse_args()
    if not 1<=a.number<=65535:p.error('invalid build number')
    if a.mode=='pack' and not a.output:p.error('pack requires --output')
    full=a.hash or a.mode=='pack'
    o=Plan(a);o.catalogue_groups();o.executable();o.calculate(full);o.rights(full);meta=o.identity()
    report=o.report()
    if a.report:
        # Never overwrite old reports or inputs. Treat an unwritable path as a hard error.
        with Path(a.report).open('xb') as f:f.write(encoded(report))
    print(json.dumps({'files':len(o.rows),'input_bytes':report['input_bytes'],'groups':o.groups,'blockers':o.problems[:100],
                     'blocker_count':len(o.problems),'identical_groups':len(report['identical_content'])},ensure_ascii=True,indent=2))
    if o.problems:return 2
    if a.mode=='pack':write_archive(o,a,meta)
    return 0
if __name__=='__main__':
    try:raise SystemExit(main())
    except (OSError,ValueError,TypeError,KeyError,struct.error) as e:
        raise SystemExit('STOP: '+str(e))
