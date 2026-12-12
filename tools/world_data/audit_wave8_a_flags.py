"""Audit the 1900 opening catalogue and the shipped overview's actual political pixels.

Run from any directory. --map-root must point to the installed regional map.
Scope and identifiers of overview components are distinct from MapPieces GPU rows.
"""
import argparse
import csv
import hashlib
import json
import os
import struct
import zlib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HIST = ROOT / 'data/world_map/historical'
DATE = '1900-01-01'
UK = 'uk_union_1801'
ABSENT = 'no_single_standard_flag'
# Independently reviewed Gleditsch–Ward codes, including documented identification flags.
BRITISH = set(map(int, '20 21 31 51 52 53 80 110 200 338 420 451 452 500 501 521 552 553 561 562 570 571 590 750 780 821 822 823 824 827 835 901 902 903 904 905 906 911 920 940 950 4781 4783 4784 5518 5519'.split()))
CANTONS = {'canada_red_ensign_1892','north_borneo_1882','new_zealand_1869','new_south_wales_1876',
           'western_australia_1870','south_australia_1876','victoria_1877','queensland_1876',
           'tasmania_1875',
           'newfoundland_1870', 'bahamas_1869', 'jamaica_1875',
           'trinidad_tobago_1889', 'barbados_1870', 'british_honduras_1870',
           'british_guiana_1875', 'malta_1898', 'gambia_1889',
           'sierra_leone_1889', 'gold_coast_1877', 'mauritius_1869',
           'ceylon_1875', 'straits_settlements_1874', 'british_new_guinea_1888',
           'fiji_1883', 'lagos_1888',
           'cape_colonial_1876','india_governor_general_1885','bsac_company_1893'}

def read(path):
    return json.loads(path.read_text(encoding='utf-8'))

def active(row, start, end):
    lo, hi = row.get(start, ''), row.get(end, '')
    return (not lo or lo <= DATE) and (not hi or DATE < hi)

def catalogue():
    units = read(HIST/'political_units_1900.json')['units']
    flags = read(HIST/'flags_1900.json')
    assert flags['record_count'] == len(flags['records'])
    assert flags['policy']['source_asset_required_for_rendered_flag'] and not flags['policy']['random_or_hash_flags_allowed']
    assert Counter(u['flag_mode'] for u in units) == flags['unit_flag_mode_counts']
    assert sum(u['status']=='sovereign' for u in units) == 53
    for key,r in flags['records'].items():
        assert r['id']==key
        if key==ABSENT:
            assert r['render_mode']=='neutral_hatch' and not r['asset_path']
        else:
            suffix=Path(r['asset_path']).suffix
            assert suffix in {'.svg', '.png'},key
            rel=f'assets/historical_flags/1900/{key}{suffix}'
            assert r['asset_path']=='res://'+rel and r['source_page'] and r['source_license'],key
            data=(ROOT/rel).read_bytes()
            digest=hashlib.sha256(data).hexdigest()
            # Git for Windows may expand LF in text SVGs. Check the original
            # bytes first so binary and mixed-ending sources remain intact.
            if digest!=r['asset_sha256'] and suffix=='.svg' and os.name=='nt':
                digest=hashlib.sha256(data.replace(b'\r\n',b'\n')).hexdigest()
            assert digest==r['asset_sha256'],key
    for u in units:
        k=u['flag_id']
        assert k in flags['records'] and bool(u['flag_mode']=='documented_absence')==(k==ABSENT),u['id']
        if k in CANTONS|{UK}:
            assert u['gwcode'] in BRITISH and (u['status']!='sovereign' or u['gwcode']==200),u['id']
    return units,flags['records']

def mapping(map_root,units,flags):
    w=read(map_root/'world.json')
    art=read(map_root/'political-flags.json')
    liveries=read(HIST/'political_visuals_1900.json')
    by_id={u['id']:u for u in units}
    previous={r['id']:r.get('visual') or '' for r in art['polities']}
    rows=[]
    for i,(p,r) in enumerate(zip(w['polities'],art['polities'],strict=True),1):
        assert p['id']==r['id']
        name=p['id']; authority=p.get('authority_id','')
        u=by_id.get(name,by_id.get(authority))
        gw=u['gwcode'] if u else int(name.split('gw_')[1]) if name.startswith('map_authority:gw_') else ''
        local=r.get('visual') or ''
        t=liveries['territories'].get(name,liveries['territories'].get(authority,{}))
        v=liveries['records'].get(local,{})
        eligible=(local in t.get('visual_ids',[]) and v.get('asset_path') and active(v,'valid_from','valid_to')
                  and art['sources'].get(local,{}).get('asset')==v.get('asset_path'))
        kept_local=eligible and (not u or u['flag_mode']=='controller_identification_flag')
        final=local if kept_local else u['flag_id'] if u else ''
        # Match the runtime loader: exact catalogue identities override stale release
        # dates; map-only supplements retain their separately registered validity.
        opening_unit=by_id.get(name)
        present=active(opening_unit,'valid_from','valid_to') if opening_unit else active(p,'from_date','to_date')
        valid_flag=bool(kept_local and r.get('flag') and active(r,'valid_from','valid_to'))
        if not present: final=''
        if not kept_local and final in flags:
            fr=flags[final].copy()
            if fr['valid_from'].startswith('before-'):fr['valid_from']=DATE
            valid_flag=active(fr,'valid_from','valid_to') and (
                fr.get('render_mode')=='neutral_hatch' if final==ABSENT
                else fr.get('render_mode')=='source_asset' and bool(fr.get('asset_path')))
        valid_flag=bool(present and final and valid_flag)
        if final in CANTONS|{UK}: assert gw in BRITISH,(name,final)
        old=previous.get(p.get('controller_id') or name,'') if present else ''
        if not old and p.get('controller_id')=='british_isles_1900':old=UK
        kind=('unmapped' if not valid_flag else 'absence' if final==ABSENT else 'union' if final==UK else 'canton' if final in CANTONS
              else 'corrected' if old==UK and final else 'other' if final else 'unmapped')
        rows.append(dict(slot=i,polity_id=name,gwcode=gw,name_zh=p.get('name_zh') or p.get('name'),date_active=int(present),
                         registered_flag=u['flag_id'] if u else '',release_legacy_visual=local,prior_opening_controller_visual=old,
                         final_visual=final,flag_valid=int(valid_flag),flag_mode=(u or p).get('flag_mode',''),
                         flag_absence_reason=(u or p).get('flag_absence_reason',''),
                         status=kind,formerly_plain_union=int(old==UK and final!=UK and bool(final))))
    return rows

def validate_opening_coverage(owners,rows):
    """Every actual land slot needs a visible opening flag or documented neutral flag.

    Owners is the flattened, water-masked raster (zero denotes no land polity).
    Check pixels before filtering dates: an erroneous future start must fail rather
    than silently remove a covered polity from the audit. Slots without land remain
    distinguishable catalogue entries, not invented territory coverage.
    """
    by_slot={row['slot']:row for row in rows}
    errors=[]
    for slot,pixels in sorted(Counter(owners).items()):
        if not slot:continue
        row=by_slot.get(int(slot))
        if row is None:
            errors.append(f'unknown political slot {slot}: {pixels} land pixels')
            continue
        label=f"{row['polity_id']} (slot {slot}, {pixels} land pixels)"
        if not row['date_active']:
            errors.append(f'{label}: not active at opening')
        elif not row['flag_valid'] or not row['final_visual']:
            errors.append(f'{label}: no valid opening flag')
        elif row['final_visual']==ABSENT and (
                row['flag_mode']!='documented_absence' or not row['flag_absence_reason'].strip()):
            errors.append(f'{label}: neutral flag requires an explicit absence reason')
    if errors:
        raise ValueError('Opening flag coverage audit failed:\n'+'\n'.join(errors))

def fixed_directory(opening):
    """Resolve the published stable district keys using the packer's region sources.

    Existence of a save key alone does not indicate a raster footprint. In particular, an
    unsuffixed modern coastal remainder only has a market parent, never a flag parent.
    """
    registry=read(HIST/'admin_id_registry.json')
    by_name={r['polity_id']:r for r in opening}
    sources={}
    for name in ('france_lower_1900_identity','german_administration_1900_identity',
                 'russian_empire_1897_identity','britain_historic_counties_identity','france_administrative_identity_1900'):
        for unit in read(HIST/(name+'.json'))['units']:
            sources[unit['id']]=(unit['polity_id'].removeprefix('state:'),name)
    for region in read(HIST/'global_admin2_1900.json')['regions']:
        sources[region['id']]=(region['polity'],'global_admin2_1900')
    for group in read(HIST/'qing_admin2_reference.json'):
        sources['administrative_region:qing_reference_'+group['id']]=('qing_empire','qing_admin2_reference')
    for gw in range(901,907):
        sources[f'administrative_region:colony_gw_{gw}']=(f'cshapes_gw_{gw}','CShapes 2.0 colonial boundaries')
    result=[]
    for region,identifier in sorted(registry.items(),key=lambda t:t[1]):
        if region.startswith('modern_admin1_fallback:'):
            polity=region.split(':',2)[2] if region.count(':')>=2 else ''
            origin='historical intersection' if polity else 'unassigned physical remainder'
        elif region.startswith('political_unit_fallback:'):
            polity=region.removeprefix('political_unit_fallback:')
            origin='political unit coverage'
        else:
            polity,origin=sources[region]
        # Match the packer's historical_regions() check for registrations absent from world.json.
        record=by_name.get(polity,{})
        result.append(dict(admin_id=identifier,region_id=region,registration_source=origin,
                           source_polity=polity,registered_polity=record.get('polity_id',''),
                           expected_opening_visual=record.get('final_visual',''),status=record.get('status','unassigned')))
    if len({r['admin_id'] for r in result})!=len(result):raise ValueError('duplicate fixed ID')
    return result


def sovereign_sources(units,flags):
    absence_evidence={
        'austria_hungary':'https://www.crwflags.com/FotW/FLAGS/ah.html',
        'sweden_norway_union':'https://heraldik.org/wp-content/uploads/2025/03/HT-106.pdf',
        'kingdom_of_bhutan':'https://fid4sa-repository.ub.uni-heidelberg.de/314/1/NationalFlag.pdf',
    }
    result=[]
    for unit in units:
        if unit['status']!='sovereign':continue
        key=unit['flag_id'];record=flags[key]
        result.append(dict(polity_id=unit['id'],name_zh=unit['name_zh'],flag_id=key,
                           role=record['flag_type'],render_mode=record['render_mode'],confidence=record['confidence'],
                           evidence=absence_evidence.get(unit['id']) or record['source_page'],
                           additional_evidence=' '.join(record.get('evidence',[])),
                           asset_path=record['asset_path'],sha256=record.get('asset_sha256',''),
                           historical_note=unit['flag_absence_reason'] if key==ABSENT else record['heraldic_zh']))
    return result


def raster(path):
    import numpy as np
    raw=(path/'world.wcm').read_bytes()
    assert raw[:8]==b'WWORGN1\0'
    end=12+struct.unpack_from('<I',raw,8)[0]
    header=json.loads(raw[12:end])
    def block(name):
        off,length,meta=header['blocks'][name]
        return zlib.decompress(raw[end+off:end+off+length]),meta
    size=read(path/'world.json')['tiles'][0]['size']
    w,h=size
    buf,meta=block('render/polity')
    if meta: raise ValueError('Overview inventory requires the original 8-bit release. Supply the fixed delta separately to the Rust piece export.')
    owners=np.frombuffer(buf,'u1').reshape(h,w,2)[:,:,0].copy()
    terrain,_=block('render/terrain')
    water=np.frombuffer(terrain,'u1').reshape(h,w,4)[:,:,2]>=192
    owners[water]=0
    return owners,water

def write_csv(path,rows):
    with path.open('w',encoding='utf-8-sig',newline='') as f:
        writer=csv.DictWriter(f,list(rows[0]),lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)

def components(owners,rows):
    import numpy as np
    from scipy import ndimage
    bounds=ndimage.find_objects(owners)
    h,w=owners.shape
    found=[]
    for row in rows:
        idx=row['slot']
        if idx>len(bounds) or bounds[idx-1] is None:continue
        yy,xx=bounds[idx-1]
        labels,n=ndimage.label(owners[yy,xx]==idx)
        parent=list(range(n+1))
        def root(i):
            while parent[i]!=i:
                parent[i]=parent[parent[i]]
                i=parent[i]
            return i
        if xx.start==0 and xx.stop==w:
            for a,b in np.unique(labels[:,[0,-1]],axis=0):
                if a and b:parent[root(b)]=root(a)
        lut=np.array([root(i) for i in range(n+1)],dtype=np.int32)
        labels=lut[labels]
        sizes=np.bincount(labels.ravel())
        for k,box in enumerate(ndimage.find_objects(labels),1):
            if box is None:continue
            ys,xs=box
            y=ys.start+yy.start
            first=np.flatnonzero(labels[ys.start,xs]==k)[0]
            x=int(first+xs.start+xx.start)
            found.append(dict(**row,overview_piece=f'{idx}:{y}:{x}',pixels=int(sizes[k]),anchor_lon=round((x+.5)*360/w-180,5),anchor_lat=round(90-(y+.5)*180/h,5)))
    assert sum(r['pixels'] for r in found)==np.count_nonzero(owners)
    return found

def configure():
    import matplotlib
    matplotlib.use('Agg')
    from matplotlib import font_manager,rcParams
    for f in font_manager.findSystemFonts():
        if f.endswith('NotoSansCJK-Regular.ttc'):
            font_manager.fontManager.addfont(f)
            rcParams['font.family']=font_manager.FontProperties(fname=f).get_name()
            break
    rcParams['axes.unicode_minus']=False

def grid(out,units,flags):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Rectangle
    from PIL import Image
    fig,axes=plt.subplots(8,7,figsize=(17,16))
    fig.patch.set_facecolor('#f7f6f0')
    fig.subplots_adjust(left=.03,right=.97,bottom=.055,top=.914,wspace=.10,hspace=.24)
    fig.text(.032,.967,'1900 年的 53 个主权政体',size=27,weight='bold',color='#1c3838')
    fig.text(.032,.935,'开局日期  1900-01-01    /    旗面取自项目登记的来源资产；三处斜线对应无单一全国标准旗的政体。',size=12,color='#445a57')
    for ax in axes.ravel():
        ax.axis('off')
    for ax,u in zip(axes.ravel(),[u for u in units if u['status']=='sovereign']):
        key=u['flag_id']; rec=flags[key]; ax.set(xlim=(0,1),ylim=(0,1))
        ax.add_patch(Rectangle((0,0),1,1,facecolor='white',edgecolor='#d7ddda',lw=.75))
        if key==ABSENT:
            ax.add_patch(Rectangle((.18,.39),.64,.49,facecolor='#c7cbca',edgecolor='#858d8b',hatch='////',lw=.5))
        else:
            img=Image.open(ROOT/rec['asset_path'][6:]).convert('RGBA')
            img=img.crop(img.getchannel('A').getbbox())
            ins=ax.inset_axes([.08,.36,.84,.55]);ins.axis('off'); ins.imshow(img)
        label=u['short_name_zh']
        ax.text(.5,.23,label,ha='center',va='center',size=9 if len(label)>11 else 11,weight='bold',color='#182f30')
        ax.text(.5,.085,key,ha='center',va='center',fontsize=7.3 if len(key)>21 else 8.2,fontfamily='DejaVu Sans Mono',color='#475c5a')
    ax=axes.ravel()[-3];ax.text(.03,.65,'50 面来源旗\n3 个斜线席位',fontsize=13,weight='bold',color='#365955',transform=ax.transAxes)
    fig.text(.032,.023,'旗型遵循各登记项的使用身份。商船旗、军旗与王室旗的适用范围见旗籍；图中保留来源资产的长宽比。',fontsize=10,color='#5b6d68')
    fig.savefig(out/'wave8_a_53_sovereign_flags_grid.png',dpi=190,facecolor=fig.get_facecolor());plt.close(fig)

def map_plot(out,owners,water,rows,pieces):
    import numpy as np
    from matplotlib import pyplot as plt
    from matplotlib.colors import to_rgb
    from matplotlib.patches import Patch
    from matplotlib.lines import Line2D
    palette={'union':'#ca3433','canton':'#f26b55','corrected':'#168664','absence':'#929a9d','other':'#e0dcca','unmapped':'#f0ebdc'}
    lut=np.zeros((256,3),dtype='u1')
    rgb=lambda c: np.uint8(np.array(to_rgb(c))*255)
    lut[0]=rgb(palette['unmapped'])
    for r in rows:lut[r['slot']]=rgb(palette[r['status']])
    img=lut[owners];img[water]=rgb('#dcecf1')
    edge=(owners[:,1:]!=owners[:,:-1])&(owners[:,1:]!=0)&(owners[:,:-1]!=0)
    img[:,1:][edge]=np.uint8(img[:,1:][edge]*.73)
    fig=plt.figure(figsize=(17.5,9.6),facecolor='#f8f7f1')
    fig.text(.037,.94,'全球政区旗帜归属',fontsize=28,weight='bold',color='#1c3838')
    fig.text(.038,.902,'1900-01-01   /   正式发布的 4096 × 2048 全球政治栅格；按开局政体与旗面来源逐格归类。',fontsize=12,color='#47605d')
    ax=fig.add_axes([.036,.18,.928,.69]);ax.imshow(img,extent=(-180,180,-90,90),interpolation='nearest',aspect='auto');ax.set_ylim(-90,90)
    ax.set_xticks(range(-180,181,60));ax.set_yticks(range(-60,81,30));ax.tick_params(labelsize=8,length=2,colors='#687c7a');ax.spines[:].set_color('#aab7b5')
    largest={}
    for p in pieces:
        if p['formerly_plain_union'] and p['status'] in ('canton','absence'):
            if p['slot'] not in largest or p['pixels']>largest[p['slot']]['pixels']:largest[p['slot']]=p
    for p in largest.values():ax.plot(p['anchor_lon'],p['anchor_lat'],'o',ms=4,mfc='none',mec='#037451',mew=1.15)
    handles=[Patch(color=palette[k],label=l) for k,l in [('union','英国本旗／控制识别旗'),('canton','米字旗角／加徽米字旗'),('corrected','解除英国本旗误绑'),('absence','有据可查的缺旗'),('other','其他已登记旗面'),('unmapped','无适用映射')]]
    handles.append(Line2D([],[],marker='o',ls='none',mfc='none',mec='#037451',label='改为当地旗面或中性斜线'))
    fig.legend(handles=handles,loc='lower left',bbox_to_anchor=(.031,.07),frameon=False,ncol=4,fontsize=10)
    fig.text(.038,.032,f'海域为浅蓝。共核对 {len(rows)} 个发布政体槽位、{len(pieces):,} 个总览陆地四连通分量。编号取自本图，不等同于固定二级政区渲染编号。',fontsize=10,color='#4d6562')
    fig.savefig(out/'wave8_a_flag_mapping_audit_map.png',dpi=190,facecolor=fig.get_facecolor());plt.close(fig)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--map-root',type=Path,default=ROOT/'rust/data/maps/regional-2026-11-14')
    parser.add_argument('--out',type=Path,default=ROOT/'local-artifacts/world-data-audit/wave8')
    args=parser.parse_args();args.out.mkdir(parents=True,exist_ok=True)
    units,flags=catalogue();rows=mapping(args.map_root,units,flags)
    owners,water=raster(args.map_root)
    validate_opening_coverage(owners.flat,rows)
    pieces=components(owners,rows)
    write_csv(args.out/'wave8_a_opening_flag_mapping.csv',rows)
    write_csv(args.out/'wave8_a_overview_flag_pieces.csv',pieces)
    write_csv(args.out/'wave8_a_fixed_district_registry.csv',fixed_directory(rows))
    write_csv(args.out/'wave8_a_53_sovereign_flag_sources.csv',sovereign_sources(units,flags))
    configure();grid(args.out,units,flags);map_plot(args.out,owners,water,rows,pieces)
    print(len(units),len(rows),len(pieces),Counter(r['status'] for r in rows))

if __name__=='__main__':
    main()
