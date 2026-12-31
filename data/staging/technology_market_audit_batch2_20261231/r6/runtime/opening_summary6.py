import json,csv,collections
from pathlib import Path
root=Path(__file__).resolve().parent; d=root/'opening-r6'
rows=[]; centerrows=[]; prior=None; stages=[]
for p in sorted(d.glob('[0-9][0-9]_*.json')):
 if p.name.endswith('ledger.json'):continue
 s=json.load(open(p));tag=p.stem;stages.append(tag)
 l=collections.defaultdict(collections.Counter);factory=collections.defaultdict(collections.Counter);plans=collections.defaultdict(collections.Counter)
 for c,x in s['local'].items():
  for g,y in x['goods'].items():
   l[x['unit']][g]+=y['inventory'];centerrows.append([tag,x['unit'],c,g,y['inventory'],y['price_centimes']])
 for x in s['plants']:
  for g,q in x['balance'].items():factory[x['polity']][g]+=q/1000
  for g,q in x['opening'].items():plans[x['polity']][g]+=q/1000
 for u,gs in s['macro'].items():
  for g,x in gs.items():rows.append([tag,u,g,x['inventory'],l[u][g] if s['local'] else None,factory[u][g],plans[u][g],x['price_centimes']])
for name,header,r in [('opening-market-stage.csv',['stage','polity','good','public_aggregate','center_sum','factory_balance','registered_initial_material_plan','price'],rows),('opening-center-stage.csv',['stage','polity','center','good','inventory','price'],centerrows)]:
 with open(d/name,'w') as f:w=csv.writer(f);w.writerow(header);w.writerows(r)
print(stages)
for r in rows:
 if r[1] in ['kingdom_of_nepal','british_isles_1900'] and r[2] in ['crude_petroleum','kerosene','coal']:print(*r)
