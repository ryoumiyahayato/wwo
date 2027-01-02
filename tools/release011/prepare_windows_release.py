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
import zlib
from pathlib import Path, PureWindowsPath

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
def local_path(value):
    # Validate before absolute() or mkdir() can normalise an unsafe component.
    p=Path(value)
    if '..' in p.parts or not os.fspath(value):
        raise ValueError(f'unsafe path: {value}')
    if os.name=='nt':
        if p.anchor and not re.fullmatch(r'[A-Za-z]:\\',p.anchor):
            raise ValueError('use a local absolute path or a relative path')
        for part in p.parts[1 if p.anchor else 0:]:
            reserved=os.path.isreserved(part) if hasattr(os.path,'isreserved') else PureWindowsPath(part).is_reserved()
            if part.endswith((' ','.')) or ':' in part or reserved:
                raise ValueError(f'unsafe Windows path component: {part}')
    return p.absolute()

def checked_stat(p):
    st=p.lstat()
    if stat.S_ISLNK(st.st_mode) or getattr(st,'st_file_attributes',0)&stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f'link/reparse not allowed: {p}')
    return st

def directory(p,create=False,protected=()):
    p=local_path(p)
    for q in [*reversed(p.parents),p]:
        try: st=checked_stat(q)
        except FileNotFoundError:
            if not create: raise
            q.mkdir()
            st=checked_stat(q)
        if not stat.S_ISDIR(st.st_mode):raise ValueError(f'not a directory: {q}')
        if any(os.path.samestat(st,source) for source in protected):
            raise ValueError(f'output inside source directory: {q}')
    return p

def destination(value,a,create_parents=False):
    p=local_path(value)
    protected=[]
    for root in (a.data,a.dlls,a.gaez,a.notices):
        if not root:continue
        if p.is_relative_to(local_path(root)):
            raise ValueError(f'output inside source directory: {p}')
        try:protected.append(checked_stat(directory(root)))
        except FileNotFoundError:pass
    # Check directory identity too, so a Windows short-name alias cannot bypass the path test.
    directory(p.parent,create=create_parents,protected=protected)
    try: checked_stat(p)
    except FileNotFoundError: return p
    raise FileExistsError(f'output exists: {p}')

def regular(p):
    p=local_path(p)
    directory(p.parent)
    st=checked_stat(p)
    if not stat.S_ISREG(st.st_mode) or st.st_size==0: raise ValueError(f'not a nonempty file: {p.name}')
    return p

def nonblank(value):
    return isinstance(value,str) and bool(value.strip())

def validate_band(p):
    # Match suitability.rs and the 5′ import geometry. Require one complete zlib stream.
    pixels=4320*2160
    decoder=zlib.decompressobj()
    with regular(p).open('rb') as src:
        while chunk:=src.read(65536):
            data=decoder.decompress(chunk,pixels+1)
            pixels-=len(data)
            if pixels<0 or decoder.unused_data or decoder.unconsumed_tail or max(data,default=0)>9:
                raise ValueError('invalid GAEZ pixel count, class or trailing data')
    if not decoder.eof or pixels:
        raise ValueError('incomplete GAEZ zlib stream or incorrect pixel count')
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
def pe_dlls(path,*,expect_dll=None):
    b=regular(path).read_bytes(); u=lambda off: struct.unpack_from('<I',b,off)[0]; h=lambda off: struct.unpack_from('<H',b,off)[0]
    pe=u(60); opt=pe+24
    if b[:2]!=b'MZ' or b[pe:pe+4]!=b'PE\0\0' or h(pe+4)!=0x8664 or h(opt)!=0x20b: raise ValueError('not Windows x64 PE32+')
    flags=h(pe+22)
    if expect_dll is not None and (not flags&0x0002 or bool(flags&0x2000)!=expect_dll):
        raise ValueError('expected executable x64 DLL' if expect_dll else 'expected x64 application')
    if not h(pe+6) or h(pe+20)<112 or u(opt+108)>(h(pe+20)-112)//8:
        raise ValueError('invalid PE sections or optional header size')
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
    if ints[2:4]!=ints[4:6] or ints[9]!=1:raise ValueError('inconsistent file/product version or not a Windows application')
    num=(ints[4]>>16,ints[4]&65535,ints[5]>>16,ints[5]&65535)
    def field(key):
        val,n=query('\\StringFileInfo\\040904B0\\'+key)
        return ctypes.wstring_at(val,n).rstrip('\0')
    label=field('ProductVersion')
    if field('FileVersion')!=label or field('OriginalFilename')!='wwo-map-lab.exe' or field('ProductName')!='WWO 1900':
        raise ValueError('unexpected game name or inconsistent Windows file version')
    return num,label

class Plan:
    def __init__(self,a):
        self.a=a; self.root=directory(a.data); self.files={}; self.case={}; self.problems=[]; self.rows=[];self.groups={};self.imports={}
        self.gaez={};self.city_counts={}
    def register(self,p,z,g,required=True):
        z=safe_rel(z);p=local_path(p)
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
        for n in ['index.json','river-topology.u32','water-geometry.qwg','hydrology-color.qhw','river-centrelines.qhl',
                  'landscape-cover-v2.qsc','regional-land-cover.qsc','terrain-detail-v1.qdt',*[f'{i}.qpk' for i in range(8)]]:
            self.data(HYD+'/'+n,'terrain')
        selections={'map':self.map,'cities':self.cities,'overlays':self.overlays,'paintings':self.paintings,'population':self.population}
        for g,fn in selections.items():
            try:fn()
            except (OSError,ValueError,KeyError,TypeError) as e:self.problems.append(f'{g} catalogue: {e}')
        self.data('models/kestrel_scout.glb','battle-model',Path(self.a.vehicle) if self.a.vehicle else None)
        # Distribute the machine-readable copy of the embedded CRU CL 2.0 layer.
        climate='data/resource-geography/cru-cl-2.rgba.zst'
        self.register(Path(__file__).absolute().parents[2]/climate,climate,'climate')
        self.suitability()
    def suitability(self):
        crops=unique_json(Path(__file__).absolute().parents[2]/'data/resource-geography/gaez-crops.json')
        codes=[entry['code'] for entry in crops]
        if len(codes)!=34 or set(codes)!=set(CROPS):raise ValueError('unexpected embedded GAEZ crop catalogue')
        policy=unique_json(self.a.gaez_policy) if self.a.gaez_policy else {}
        if not isinstance(policy,dict):raise ValueError('invalid GAEZ coverage policy')
        available=set(); expected={f'{c}-{s}' for c in codes for s in 'rg'}
        if set(policy)-expected: self.problems.append('unknown GAEZ code in approved coverage')
        if not policy:self.problems.append('missing sourced GAEZ coverage decision (34 named crops, two potential bands each)')
        for key in sorted(expected):
            n='resource-geography/gaez-v4/'+key+'.u8.z'; p=Path(self.a.gaez)/Path(n).name if self.a.gaez else self.root/n
            chosen=policy.get(key,{})
            if not isinstance(chosen,dict):raise ValueError('invalid GAEZ decision')
            try: regular(p)
            except FileNotFoundError:
                documented=chosen.get('status')=='upstream-unavailable' and nonblank(chosen.get('source'))
                self.gaez[key]='upstream-unavailable' if documented else 'missing-unverified'
                if policy and not documented:self.problems.append('missing or unverified GAEZ band: '+key)
                continue
            self.data(n,'gaez',p)
            try:validate_band(p)
            except (OSError,ValueError,zlib.error) as e:
                self.gaez[key]='invalid'
                self.problems.append(f'{key}: {e}')
            else:
                available.add(key)
                self.gaez[key]='include' if chosen.get('status')=='include' else 'present-unreviewed'
                if policy and chosen.get('status')!='include':self.problems.append('unapproved existing GAEZ band: '+key)
        if any(k.endswith('-g') and k[:-1]+'r' not in available for k in available):self.problems.append('irrigated band without selectable rainfed counterpart')
        if not any(k.endswith('-r') for k in available): self.problems.append('no selectable rainfed GAEZ band; crop suitability feature absent')
        if not any(k.endswith('-g') for k in available): self.problems.append('no gravity-irrigated GAEZ band; irrigation feature absent')
    def map(self):
        world=self.catalogue(MAP+'/world.json','regional-map'); tiles=world['tiles']
        names=[leaf(i['path'],r'(?:tiles/)?[A-Za-z0-9_+-]+\.wcm') for i in tiles]
        if world.get('map_release')!=MAP.split('/')[1] or len(set(names))!=638 or len(names)!=638 or names[0]!='world.wcm' or sum(x.startswith('tiles/r68-surface-') for x in names)!=282:raise ValueError('wrong formal map inventory/version')
        for n in [*names,'political-flags.json','political-flags-hd.png.wwo','galactic-chart.png.wwo']:self.data(MAP+'/'+n,'regional-map')
    def cities(self):
        c=self.catalogue('city-models/catalogue.json','city-models')
        if c.get('version') not in ('wwo-city-models-v1','wwo-city-models-v2') or not c['cities']:raise ValueError('empty/unknown city catalogue')
        plans={};unplanned=[];tiles=set()
        for city in c['cities']:
            if city.get('plan') is not None:
                plan=leaf(city['plan'],r'[A-Za-z0-9_.-]+\.geojson')
                city_id=city.get('id')
                if not nonblank(city_id) or city_id in plans or plan in plans.values():
                    raise ValueError(f'missing or duplicate city plan identity: {plan}')
                plans[city_id]=plan
                name='city-models/'+plan
                self.data(name,'city-models')
                if 'data/'+name in self.files:
                    doc=unique_json(self.root/name)
                    if doc.get('type')!='FeatureCollection' or doc['wwo']['city_id']!=city_id:
                        self.problems.append('wrong city plan identity: '+plan)
            else:unplanned.append(city['name'])
            for t in city['tiles']:
                tile=leaf(t['file'],r'[A-Za-z0-9_.-]+\.wcb')
                if tile in tiles:raise ValueError('duplicate city tile: '+tile)
                tiles.add(tile)
                self.data('city-models/'+tile,'city-models')
        self.city_counts={'entries':len(c['cities']),'plans':len(plans),'without_plan':unplanned,'tiles':len(tiles)}
        if len(c['cities'])!=303 or len(plans)!=301 or sorted(unplanned)!=['London','Paris'] or len(tiles)!=23303:
            raise ValueError('expected 303 city entries, 301 plans, London and Paris without plans, 23303 city tiles')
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
            try:dep=pe_dlls(p,expect_dll=z.endswith('.dll'))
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
            row={'path':z,'group':g,'bytes':checked_stat(regular(p)).st_size}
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
        audience=getattr(self.a,'audience','redistribution')
        internal=audience=='internal-test'
        if r.get('audience','redistribution')!=audience:
            self.problems.append('requested audience and rights ledger differ')
        if not internal and 'public_distribution_authorized' in r and r['public_distribution_authorized'] is not True:
            self.problems.append('rights ledger prohibits public distribution')
        expected='project-internal-test-approved' if internal else 'redistribution-approved'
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
            if d.get('decision')!=expected or not all(nonblank(d.get(k)) for k in ('source','license','reviewer')) or d.get('sha256')!=info['sha256'] or not isinstance(d.get('notices'),list) or not d['notices'] or not all(n in licence_files for n in d['notices']):
                self.problems.append('rights or digest not verified for group: '+g)
        if internal:
            if (r.get('embedded_content_internal_use_reviewed') is not True
                    or r.get('geographic_sources_internal_use_reviewed') is not True
                    or r.get('public_distribution_authorized') is not False
                    or not nonblank(r.get('public_distribution_pending'))):
                self.problems.append('project-only review and explicit public distribution prohibition required')
        elif r.get('embedded_content_and_crate_licenses_reviewed') is not True or r.get('geographic_source_restrictions_reviewed') is not True:
            self.problems.append('embedded assets, libraries and underlying geographical licences require explicit review')
    def identity(self):
        if not self.a.receipt or not self.a.binary_sha256 or not self.a.source_sha:
            self.problems.append('missing independent release build receipt, verified binary SHA-256 or source SHA');return {}
        meta=unique_json(self.a.receipt)
        product=f'WWO 1900 — 0.11 · Build {self.a.number:03}'
        if not (re.fullmatch('[0-9a-f]{40}',self.a.source_sha)
                and meta.get('commit')==self.a.source_sha and meta.get('short_commit')==self.a.source_sha[:9]
                and meta.get('channel')=='release' and meta.get('version')=='0.11'
                and meta.get('label')==product and meta.get('build')==f'{self.a.number:03}'
                and isinstance(meta.get('run'),str) and re.fullmatch(r'[1-9][0-9]*-[1-9][0-9]*',meta['run'])):
            self.problems.append('build receipt is not for this numbered, identified Release')
        actual=next((r.get('sha256') for r in self.rows if r['path']=='wwo-map-lab.exe'),None)
        if not re.fullmatch('[0-9a-f]{64}',self.a.binary_sha256) or actual!=self.a.binary_sha256:
            self.problems.append('binary differs from independently verified formal artifact digest or --hash missing')
        if 'wwo-map-lab.exe' in self.files and re.fullmatch('[0-9a-f]{40}',self.a.source_sha):
            marker=f'{self.a.number}|{self.a.source_sha}|clean|release'.encode('ascii')
            import mmap
            with regular(self.files['wwo-map-lab.exe'][0]).open('rb') as binary, mmap.mmap(binary.fileno(),0,access=mmap.ACCESS_READ) as raw:
                if raw.find(marker)<0:self.problems.append('formal embedded identity does not match receipt/source')
        return {k:meta[k] for k in ('label','version','channel','commit','short_commit','build','run') if k in meta}
    def report(self):
        by=collections.defaultdict(list)
        for row in self.rows:
            if row.get('sha256'):by[row['sha256']].append(row['path'])
        return {'files':self.rows,'groups':self.groups,'input_bytes':sum(r['bytes'] for r in self.rows),
                'identical_content':[v for v in by.values() if len(v)>1],
                'city_catalogue':self.city_counts,'gaez_bands':self.gaez,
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

def player_readme(label,internal=False):
    text = fr"""{label}
Windows x64 非商业开发测试版

开始游戏
1. 将整个 ZIP 解压到一个新文件夹。保留 data、licenses 和程序旁的其他文件。
2. 运行前请阅读 licenses 文件夹中的许可和署名说明。第三方许可汇总见 Third-Party.md。
   HydroSHEDS 水文组件的最终用户条款详见 Terrain.md 和 HydroSHEDS-License.pdf。
   这些条款不影响开放数据和开源软件各自的许可。
3. 双击解压后的 wwo-map-lab.exe 进入首页。需要支持 Vulkan 的显卡和驱动。
   游戏默认读取同目录的 data，无需修改旧版 runtime.json。

个人存档
将下一行复制到文件资源管理器地址栏，按回车打开默认存档目录。
%LOCALAPPDATA%\WWO-Rust-Candidate\profiles\Release011\formal-world
双击 Play-WWO.cmd 也可启动游戏，固定使用 Release011 档案。
如果你设置过 WWO_RUST_PROFILE，直接双击 EXE 会使用指定档案。请将路径中的 Release011 换成该档案名。

数据与素材署名（许可文件均在 licenses 文件夹内）
部分地图数据 © OpenStreetMap contributors，巴黎街区和道路来自 Paris Time Machine，开放数据库许可 ODbL 1.0，详见 Cities.md。
地图与人口资料见 Map-Population.md。地貌和水文见 Terrain.md。作物适宜性见 GAEZ.md。
地理、交通和 CRU CL 2.0 气候资料见 Geography-Transport.md。
气候衍生数据库按 ODbL 1.0 随包提供，文件为 data/resource-geography/cru-cl-2.rgba.zst。
美术、旗帜与涂装见 Art-WWO.md、Art-Flags.md 和 Art-Liveries.md。
Rust 依赖及其许可见 Rust-THIRD-PARTY.txt。
"""
    if internal:
        text=text.replace('Windows x64 非商业开发测试版','Windows x64 项目内部开发测试版：禁止公开下载、对外分发或转发整包。内部验收不构成对外发行许可。',1)
    return text.replace('\n','\r\n').encode('utf-8-sig')

def write_archive(plan,a,meta):
    if plan.problems:raise ValueError('blocked plan cannot produce an archive')
    out=local_path(a.output)
    name=f'WWO-0.11-Build{a.number:03}-Windows-x64.zip'
    target=destination(out/name,a,create_parents=True)
    side=destination(out/(name+'.sha256'),a)
    generated={'Play-WWO.cmd':LAUNCH,'build.json':encoded(meta),'README-START.txt':player_readme(meta['label'],a.audience=='internal-test')}
    rows={r['path']:r for r in plan.rows}
    for z,b in generated.items():rows[z]={'path':z,'bytes':len(b),'sha256':hashlib.sha256(b).hexdigest(),'group':'release-metadata'}
    # List the two metadata files as well, without a circular digest dependency.
    manifest=encoded({'audience':a.audience,'files':[rows[z] for z in sorted(rows)],'index_files':['MANIFEST.json','SHA256SUMS.txt']})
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
        sh=Path(temp)/(name+'.sha256')
        with sh.open('x',encoding='ascii') as f:f.write(h+'  '+name+'\n')
        directory(out)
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
    p.add_argument('--audience',choices=('redistribution','internal-test'),default='redistribution',help='internal-test requires separate source-reviewed project-only rights ledger; never grants external distribution')
    a=p.parse_args()
    if not 1<=a.number<=65535:p.error('invalid build number')
    if a.mode=='pack' and not a.output:p.error('pack requires --output')
    full=a.hash or a.mode=='pack'
    o=Plan(a);o.catalogue_groups();o.executable();o.calculate(full);o.rights(full);meta=o.identity()
    report=o.report();report['audience']=a.audience
    if a.report:
        # Never overwrite old reports or inputs. Treat an unwritable path as a hard error.
        with destination(a.report,a).open('xb') as f:f.write(encoded(report))
    print(json.dumps({'files':len(o.rows),'input_bytes':report['input_bytes'],'groups':o.groups,'blockers':o.problems[:100],
                     'blocker_count':len(o.problems),'identical_groups':len(report['identical_content'])},ensure_ascii=True,indent=2))
    if o.problems:return 2
    if a.mode=='pack':write_archive(o,a,meta)
    return 0
if __name__=='__main__':
    try:raise SystemExit(main())
    except (OSError,ValueError,TypeError,KeyError,AttributeError,EOFError,zlib.error,struct.error) as e:
        raise SystemExit('STOP: '+str(e))
