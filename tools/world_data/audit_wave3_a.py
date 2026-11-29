#!/usr/bin/env python3
"""Validate Wave 3-A and render its requested figures from Rust engine exports.

First run the domain tests with WWO_RESOURCE_AUDIT_PATH and WWO_DEMAND_AUDIT_PATH
pointing into local-artifacts/world-data-audit/wave3 (see its README). Then:
  python tools/world_data/audit_wave3_a.py --plots
No external data downloads; matplotlib/numpy are needed only for plotting.
"""
from __future__ import annotations
import argparse
from collections import Counter
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HIST = ROOT / 'data/world_map/historical'
OUT = ROOT / 'local-artifacts/world-data-audit/wave3'
STRATEGIC = ['coal','iron_ore','copper_ore','crude_petroleum','natural_rubber','raw_cotton','wheat','timber','fish']
CONTINENTS = ['North America','South America','Europe','Africa','Asia','Oceania']


def read(path):
    return json.loads(path.read_text(encoding='utf-8'))


def continent(point):
    """Physical six-continent display bins, not political or market boundaries."""
    x,y = point
    if x < -30: return 'North America' if y > 12 or (x < -77 and y > 7) else 'South America'
    if x > 110 and y < -10 or x < -130 and y < 0: return 'Oceania'
    if -20 < x < 53 and y < 37 and not (x > 43 and y > 12): return 'Africa'
    if y > 35 and x < 60: return 'Europe'
    return 'Asia'


def validate():
    data = read(HIST/'district_resources_1900.json')
    registry = read(HIST/'admin_id_registry.json')
    ids = set(registry.values())
    districts = {r[0]:r for r in data['districts']}
    assert len(districts) == len(data['districts']) == 8722
    assert set(districts) <= ids
    catalog = read(ROOT/'data/alpha/commodity_market_1900.json')
    goods = {g['commodity_id']:g for g in catalog['commodities']}
    recipes = {r['recipe_id']:r for r in catalog['recipes']}
    parameters = read(ROOT/'data/alpha/household_demand_1900.json')
    assert set(parameters['commodities']) <= goods.keys()
    assert [p['class'] for p in parameters['profiles']] == ['manual','smallholder','salaried','proprietor','unclassified']
    calibration = data['strategic_calibration']
    units = read(HIST/'political_units_1900.json')['units']
    sovereigns = {u['id']:u for u in units if u['relationship']=='independent_state'
                  and u['valid_from'] <= '1900-01-01' <= u['valid_to']}
    assert len(sovereigns)==53
    countries = read(ROOT/'data/alpha/historical_world_economy_1900/countries_compact.json')
    col = countries['field_order'].index('entity_id')
    markets = {r[col] for r in countries['rows']}
    crosswalk = {p:r['economy_entity_id'] for r in read(HIST/'major_economy_polity_crosswalk_1900.json')['records'] for p in r['polity_ids']}
    aliases = calibration['market_aliases']
    assert set(aliases.values()) <= markets
    known_political = {u['id'] for u in units}
    # Geography-only colonies keep their official identities, without inventing a market.
    geography_only = []
    seen = set()
    for r in calibration['minerals']:
        key = (r['admin_id'],r['commodity_id'])
        assert key not in seen; seen.add(key)
        assert r['admin_id'] in districts and r['commodity_id'] in goods
        assert districts[r['admin_id']][1] == r['market_polity']
        assert r['market_polity'] in known_political or 'political_unit_fallback:'+r['market_polity'] in registry
        assert type(r['capacity_ceiling_milli']) is int and r['capacity_ceiling_milli']>0
        assert 0 <= r['available_1900_bp'] <= 10000 and r['opening_output_milli']==0
        if (r['first_commercial_year'] or 0)>1900: assert r['available_1900_bp']==0
        unit = crosswalk.get(r['market_polity'], aliases.get(r['market_polity'],r['market_polity']))
        if unit not in markets: geography_only.append(r['name'])
    seen = set()
    for r in calibration['renewables']:
        assert r['commodity_id'] in goods and 0<=r['capacity_bp']<=20000 and 0<=r['available_1900_bp']<=10000
        for id in r['districts']:
            assert id in districts and (id,r['commodity_id']) not in seen
            seen.add((id,r['commodity_id']))
    capacities = read(OUT/'wave3_a_resource_capacities.json')
    assert {r['admin_id'] for r in capacities} == set(districts)
    coverage = {c:{g:0 for g in STRATEGIC} for c in CONTINENTS}
    sovereign_coverage = {p:{g:0 for g in STRATEGIC} for p in sovereigns}
    for r in capacities:
        assert set(r['eligible_milli'])<=goods.keys()
        assert set(r['available_milli'])<=r['eligible_milli'].keys()
        assert all(type(q) is int and 0<=q<=r['eligible_milli'][g] for g,q in r['available_milli'].items())
        c=continent(r['point'])
        for g in STRATEGIC:
            if r['eligible_milli'].get(g,0)>0:
                coverage[c][g]+=1
                if r['market_polity'] in sovereigns:sovereign_coverage[r['market_polity']][g]+=1
    assert all(sum(r.values())>0 for r in coverage.values())
    assert all(sum(r.values())>0 for r in sovereign_coverage.values())
    global_counts={g:{'eligible_districts':sum(r['eligible_milli'].get(g,0)>0 for r in capacities),
                      'available_1900_districts':sum(r['available_milli'].get(g,0)>0 for r in capacities)} for g in STRATEGIC}
    # Trace each enterprise input to registered primary resources through the formal recipe DAG.
    primary={g for r in capacities for g,q in r['eligible_milli'].items() if q>0}
    possible=set(primary)
    for _ in recipes:
        before=len(possible)
        for r in recipes.values():
            if r['inputs'] and all(x['commodity_id'] in possible for x in r['inputs']):
                possible.update(x['commodity_id'] for x in r['outputs'])
        if len(possible)==before:break
    enterprises=read(HIST/'industrial_enterprises_1900.json')['sites']
    for site in enterprises:
        assert site['district'] in registry and site['polity'] in known_political
        assert site['recipe'] in recipes
        assert set(site['opening_stock_milli'])<=goods.keys()
        assert all(i['commodity_id'] in possible for i in recipes[site['recipe']]['inputs']),site['key']
    curves=read(OUT/'wave3_a_class_demand_samples.json')
    assert len(curves)==4*181
    endpoints={}
    for c in ['manual','smallholder','salaried','proprietor']:
        points=[p for p in curves if p['class']==c]
        assert [p['wealth_days'] for p in points]==list(range(181))
        assert all(sum(p['spending_centimes'])<=p['savings_centimes']+p['income_centimes'] for p in points)
        engel=[p['food_spending_centimes']*10000//sum(p['spending_centimes']) for p in points]
        assert all(b<=a+2 for a,b in zip(engel,engel[1:])),c
        assert engel[-1]<engel[0]
        endpoints[c]=[engel[0],engel[-1]]
    report={'status':'PASS','districts':len(districts),'sovereigns_covered':len(sovereign_coverage),
        'mineral_records_before':len(data['sites']),'calibrated_mineral_records':len(calibration['minerals']),
        'new_mineral_records':len({(r['admin_id'],r['commodity_id']) for r in calibration['minerals']} - {(r[0],r[1]) for r in data['sites']}),
        'renewable_district_bindings':len(seen),'enterprise_recipe_chains_checked':len(enterprises),
        'global_resource_district_counts':global_counts,
        'continent_district_counts':coverage,'sovereign_district_counts':sovereign_coverage,
        'geography_only_new_sites_without_existing_market':geography_only,
        'unchanged_unassigned_geographic_rows':sum(not r[1] for r in districts.values()),
        'class_parameters':parameters['profiles'],'price_elasticity_bp':parameters['price_elasticity_bp'],
        'engel_endpoints_bp':endpoints,
        'basis':'Resource ceilings exported by Rust; zero output grants. Geographic coverage is distinct from active markets. All quantity/currency logic is fixed-point at the existing floating-market adapter. Curves use standardized baskets and ample supply, not historical observations.'}
    OUT.mkdir(parents=True,exist_ok=True)
    (OUT/'wave3_a_validation.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    return data,capacities,curves,report


def plots(data,capacities,curves,report):
    import numpy as np
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    from matplotlib.colors import LogNorm
    from matplotlib.lines import Line2D
    from matplotlib.patches import Polygon, Patch
    plt.rcParams.update({'font.family':'DejaVu Sans','font.size':10,'axes.spines.top':False,'axes.spines.right':False})
    coast=read(ROOT/'data/world_map/world_coastlines.json')['features']
    fig=plt.figure(figsize=(18,10),facecolor='#f8fafc')
    ax=fig.add_axes([.045,.22,.91,.66],facecolor='#eaf1f6')
    for feature in coast:
        for poly in feature['polygons']:
            ax.add_patch(Polygon(poly['outer'],facecolor='#eef0ed',edgecolor='#bbc6cb',lw=.35,zorder=1))
    districts=data['districts']
    # Area-weighted binned land exposure, with no interpolation over missing data.
    heat,x,y=np.histogram2d([r[2] for r in districts],[r[3] for r in districts],
        bins=[np.arange(-180,181,3),np.arange(-60,85,3)],weights=[r[4] for r in districts])
    h=ax.pcolormesh(x,y,np.ma.masked_less_equal(heat.T,0),cmap='YlOrBr',norm=LogNorm(vmin=10,vmax=max(heat.max(),11)),alpha=.6,rasterized=True,zorder=2)
    cb=fig.colorbar(h,ax=ax,orientation='horizontal',fraction=.035,pad=.07,shrink=.3)
    cb.set_label('Cropland exposure per 3° cell (km², log scale)',fontsize=9)
    style={'coal':('#293741','s','Coal'),'iron_ore':('#bb593e','^','Iron ore'),
           'crude_petroleum':('#8c4eb7','D','Petroleum'),'copper_ore':('#d29035','P','Copper'),
           'natural_rubber':('#7b9360','o','Rubber'),'raw_cotton':('#a94e7e','v','Cotton'),'fish':('#218b9b','o','Coastal fishery')}
    positions={r['admin_id']:r['point'] for r in capacities}
    source_sites={r['resource_id']:r for r in read(ROOT/'data/resource-geography/sites-1900.json')}
    minerals={}
    for id,g,source in data['sites']:
        point=source_sites.get(source,{}).get('geometry',{}).get('coordinates',positions[id])
        minerals[(id,g)] = (point,True)
    for r in data['strategic_calibration']['minerals']:
        minerals[(r['admin_id'],r['commodity_id'])]=([r['longitude_milli']/1000,r['latitude_milli']/1000],r['available_1900_bp']>0)
    for good,(color,marker,label) in style.items():
        if good in ('natural_rubber','raw_cotton','fish'):
            # Show commercially significant calibrated crop ceilings / sizeable coasts.
            threshold={'natural_rubber':10000,'raw_cotton':50000,'fish':300000}[good]
            points=[r['point'] for r in capacities if r['eligible_milli'].get(good,0)>=threshold]
            if points: ax.scatter(*np.array(points).T,s=9 if good=='fish' else 13,c=color,marker=marker,alpha=.65,lw=0,zorder=3)
        else:
            for (id,g),(point,active) in minerals.items():
                if g==good:ax.scatter(*point,s=42,marker=marker,facecolors=color if active else 'none',edgecolors=color,lw=.9,zorder=5)
    annotations=[('Ruhr',(7.04,51.49),(-22,63)),('Donbas / Kryvyi Rih',(36,48),(42,65)),
        ('Baku',(49.9,40.4),(65,56)),('Kailuan',(118.2,39.6),(128,54)),('Texas / Pennsylvania',(-96,32),(-143,55)),
        ('Gulf: geology only',(49.3,31.94),(65,25)),('Egyptian cotton',(31,30),(3,23)),
        ('Amazon rubber',(-61,-3),(-92,-17)),('Congo rubber',(23,-2),(4,-18)),
        ('Malaya: young estates',(102,3),(111,15)),('Lota coal',(-73,-37),(-107,-48)),
        ('Witbank / Okiep',(26,-27),(42,-44)),('NSW / Collie coal',(138,-33),(116,-51))]
    for label,point,xy in annotations:
        ax.annotate(label,point,xytext=xy,fontsize=8,color='#263844',ha='center',zorder=7,
            bbox={'boxstyle':'round,pad=.25','fc':'#ffffff','ec':'none','alpha':.87},
            arrowprops={'arrowstyle':'-','color':'#647780','lw':.55})
    ax.set(xlim=(-180,180),ylim=(-60,82),xlabel='Longitude',ylabel='Latitude')
    ax.set_xticks(range(-180,181,60));ax.set_yticks(range(-60,81,30));ax.grid(alpha=.15,lw=.5)
    handles=[Line2D([],[],marker=m,color='none',markerfacecolor=c,markeredgecolor=c,label=l,markersize=6) for c,m,l in style.values()]
    handles += [Line2D([],[],marker='D',color='none',markerfacecolor='none',markeredgecolor='#8c4eb7',label='Hollow = dormant / zero 1900 automatic extraction')]
    fig.legend(handles=handles,loc='lower center',bbox_to_anchor=(.5,.11),ncol=4,frameon=False,fontsize=9)
    fig.text(.045,.947,'WWO / WAVE 3-A',fontsize=12,color='#697b88',weight='bold')
    fig.text(.045,.905,'1900 · Global resource endowments',fontsize=25,color='#122d3f',weight='bold')
    fig.text(.955,.924,f"{report['sovereigns_covered']}/53 sovereigns  ·  8,722 districts  ·  six continents",ha='right',fontsize=12,color='#365564')
    fig.text(.045,.065,'Eligibility and land exposure; symbols do not represent opening output. Cotton and rubber use calibrated regional suitability.',fontsize=10,color='#445b69')
    fig.text(.045,.035,'LUH2 1900 land estimates · historical site sources in the resource table · Natural Earth physical backdrop; no modern political claims.',fontsize=9,color='#647780')
    fig.savefig(OUT/'wave3_a_global_strategic_resources_map.png',dpi=300,facecolor=fig.get_facecolor());plt.close(fig)

    fig,axes=plt.subplots(2,2,figsize=(15,10),sharex=True,sharey=True,facecolor='#f8fafc')
    titles={'smallholder':'Farmers / smallholders','manual':'Workers / service households','salaried':'Salaried / professional households','proprietor':'Capitalists / landlords'}
    colors=['#ce9153','#559ca5','#756ba5']
    for ax,c in zip(axes.flat,['smallholder','manual','salaried','proprietor']):
        points=[p for p in curves if p['class']==c];xx=np.array([p['wealth_days'] for p in points]);yy=np.array([p['spending_centimes'] for p in points],dtype=float).T
        total=yy.sum(axis=0);shares=100*yy/total
        ax.stackplot(xx,shares,colors=colors,alpha=.88)
        engel=np.array([p['food_spending_centimes'] for p in points])*100/total
        ax.plot(xx,engel,color='#152f40',lw=2,ls='--')
        profile=next(p for p in report['class_parameters'] if p['class']==c)
        ax.set_title(titles[c],loc='left',fontsize=14,color='#17384b',weight='bold',pad=12)
        ax.text(.98,.96,f"Food share {engel[0]:.1f}% → {engel[-1]:.1f}%",transform=ax.transAxes,ha='right',va='top',fontsize=10,color='#fff',bbox={'fc':'#17384b','ec':'none','alpha':.8,'boxstyle':'round,pad=.4'})
        ax.set(xlim=(0,180),ylim=(0,100),xticks=range(0,181,30),yticks=range(0,101,20))
        ax.grid(axis='y',color='white',lw=.7,alpha=.45);ax.set_axisbelow(False)
    for ax in axes[1]:ax.set_xlabel('Savings / daily survival basket cost (days)',fontsize=11)
    for ax in axes[:,0]:ax.set_ylabel('Share of funded daily consumption (%)',fontsize=11)
    fig.subplots_adjust(left=.07,right=.97,bottom=.16,top=.84,hspace=.24,wspace=.10)
    fig.text(.07,.945,'WWO / WAVE 3-A',fontsize=12,color='#697b88',weight='bold')
    fig.text(.07,.902,'Wealth changes the household basket',fontsize=25,color='#122d3f',weight='bold')
    handles=[Patch(facecolor=c,label=l) for c,l in zip(colors,['Survival: staples, fuel, basic clothing','Everyday improvements','Affluent manufactured consumption'])]
    handles.append(Line2D([],[],color='#152f40',ls='--',lw=2,label='Engel coefficient: all food / total spending'))
    fig.legend(handles=handles,loc='lower center',bbox_to_anchor=(.5,.07),ncol=2,frameon=False,fontsize=10)
    fig.text(.07,.032,'Sensitivity scenarios from the actual Rust purchase engine; ample supply and fixed reference prices. Income = 1 + savings-days / 60 survival baskets per day.',fontsize=9,color='#647780')
    fig.savefig(OUT/'wave3_a_class_demand_curves.png',dpi=300,facecolor=fig.get_facecolor());plt.close(fig)


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--plots',action='store_true');args=parser.parse_args()
    result=validate()
    if args.plots:plots(*result)
    report=result[-1]
    print(json.dumps({k:report[k] for k in ['status','districts','sovereigns_covered','new_mineral_records','renewable_district_bindings','enterprise_recipe_chains_checked','continent_district_counts','engel_endpoints_bp']},indent=2))


if __name__=='__main__':main()
