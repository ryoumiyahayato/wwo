"""1900-01-01. Read-only catalogue arithmetic; no runtime, seed or game clock."""
from collections import defaultdict
from pathlib import Path
import json, math, re
W=Path(__file__).resolve().parent
R=W.parent.parent/'wwo-population-foundation-v32'
S=R/'rust/strategic-host/src'
def read(p): return p.read_text(encoding='utf-8-sig')
def load(p): return json.loads(read(p))
def line(p,s):
    return next(i for i,l in enumerate(read(p).splitlines(),1) if s in l)
def clamp(x,a,b): return min(b,max(x,a))
A=R/'data/alpha/commodity_market_1900.json'
B=R/'data/world_map/historical/industrial_enterprises_1900.json'
C=R/'data/alpha/historical_world_economy_1900/countries_compact.json'
a,b,c=map(load,(A,B,C))
units=[dict(zip(c['field_order'],r)) for r in c['rows']]
bg=S/'formal_macro/local.rs'
workers={g:float(hours) for g,hours in re.findall(r'\("([^"]+)", ([\d.]+)\)',read(bg).split('const PRIMARY_SHIFT_HOURS:')[1].split('];')[0])}
floor={g:float(hours) for g,hours in re.findall(r'\("([^"]+)", "[^"]+", [\d.]+, ([\d.]+)\)',read(bg).split('const WORKSHOPS:')[1].split('];')[0])}
floor.update(wheat=40.,maize=58.,potatoes=28.,milk=84.)
minerals={'coal':'coal','iron_ore':'iron_ore','copper_ore':'copper','crude_petroleum':'petroleum','timber':'timber'}
def factor(g,n):
    i=g['commodity_id'];cat=g['category']
    if i in minerals:return clamp(n[minerals[i]+'_index']/70,0,2.5)
    ag=n['agriculture_capacity_index']/100
    ind=n['industrial_capacity_index']/100
    if cat in ('agricultural_food','agricultural_raw'):return clamp(ag,.05,2.2)
    if cat in ('industrial_intermediate','capital_good','mass_manufacture','processed_food','military_good'):return clamp(ind,.03,2.4)
    return clamp((ag+ind)/2,.05,1.8)
def demand(g,n):
    income=clamp(n['gdp_pc_value']/2200,.25,3)
    return g['base_daily_units_per_million']*n['population_value']/1e6*clamp(1+(income-1)*g['income_elasticity_bp']/10000,.3,3.5)
goods={}
for g in a['commodities']:
    i=g['commodity_id']
    d=sum(demand(g,n) for n in units)
    I=sum(max(demand(g,n)*(8+22*factor(g,n)),40*factor(g,n)) for n in units)
    if i=='electricity_service':I=0
    goods[i]=dict(name=g['name_zh'],unit=g['unit_name_zh'],category=g['category'],base_demand=d,opening_inventory=I,
        gross_demand=d,routes=[],named_capacity=0,named_inputs=0,lines=[],source_line=line(A,'"commodity_id": "'+i+'"'),
        price=g['base_price_centimes'],rate=g['base_daily_units_per_million'],elasticity=g['income_elasticity_bp'])
def flows(items): return {row['commodity_id']:row['units'] for row in items}
pending=[]
def process(r,ins,outs,h,loc):
    p=next(iter(outs))
    if len(outs)==1 and p in floor:h=outs[p]*floor[p]
    pending.append((p,outs[p],ins,outs))
    for i,q in outs.items():
        goods[i]['routes'].append(dict(id=r,units=q,hours=h,loc=loc,inputs=ins))
for rec in a['recipes']:
    name=rec['recipe_id']
    ins=flows(rec['inputs']);outs=flows(rec['outputs'])
    h=rec['workers_per_batch']*8
    loc='商'+str(line(A,'"recipe_id": "'+name+'"'))
    if name=='farm_livestock':process(name,{},dict(milk=outs.pop('milk')),h,loc)
    if name=='bakery':h=outs['bread']*64
    process(name,ins,outs,h,loc)
process('sugar_refinery',{'coal':.5},{'sugar':1},160,'地683–694')
seen=set()
for i,r in goods.items():
    if not r['routes'] and i in workers:
        r['routes'].append(dict(id='primary',units=1,hours=workers[i],loc='地'+str(line(bg,'("'+i+'", '+str(int(workers[i]))+'.')),inputs={}))
        seen.add(i)
order=[]
while pending:
    k=next(k for k,(_,_,ins,_) in enumerate(pending) if set(ins)<=seen)
    p,q,ins,outs=pending.pop(k);order.append((p,outs,ins));seen.update(outs)
main_products={p for p,_,_ in order}|{i for i,g in goods.items() if g['routes'] and g['routes'][0]['id']=='primary'}
supplied=defaultdict(float)
for p,outs,ins in reversed(order):
    if not ins:continue
    batches=max(max(0,goods[i]['gross_demand']-supplied[i])/q for i,q in outs.items() if i==p or i not in main_products)
    for i,q in outs.items():supplied[i]+=q*batches
    for i,input_qty in ins.items():
        goods[i]['gross_demand']+=batches*input_qty
methods={m['recipe']:m for m in load(R/'data/alpha/tech_pm_1900_1925.json')['methods'] if m['id']==m['recipe']}
for site in b['sites']:
    rec=next(r for r in a['recipes'] if r['recipe_id']==site['recipe'])
    method=methods.get(site['recipe'])
    def site_units(key):
        return {i:q/1000 for i,q in method[key+'_milli'].items()} if method else flows(rec[key])
    for i,units_out in site_units('outputs').items():
        goods[i]['named_capacity']+=units_out*site['daily_capacity']
        goods[i]['lines'].append(line(B,'"key": "'+site['key']+'"'))
    for i,units_in in site_units('inputs').items():
        goods[i]['named_inputs']+=units_in*site['daily_capacity']
if __name__=='__main__':
    (W/'commodities.json').write_text(json.dumps(goods,ensure_ascii=False,indent=2),encoding='utf8')
    print(len(goods),sum(g['base_demand']>0 for g in goods.values()),sum(n['population_value'] for n in units))
    for i,g in goods.items():print(i,*(round(g[k],3) for k in ['base_demand','gross_demand','opening_inventory','named_capacity']))
