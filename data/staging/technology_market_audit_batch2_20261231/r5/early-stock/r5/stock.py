import json,csv,zipfile,sys,hashlib
from collections import defaultdict
from pathlib import Path
from decimal import Decimal as D
z=zipfile.ZipFile(sys.argv[1]);src=zipfile.ZipFile(sys.argv[2]);out=Path(sys.argv[3]);out.mkdir(exist_ok=True)
s=[json.loads(z.read(f'r1-day{i}.json'),parse_float=D) for i in range(3)]
cat={g['commodity_id']:g for g in json.load(open(Path(__file__).parent/'catalog.json'))}
inputs=defaultdict(lambda:D(0))
for x in csv.DictReader(src.read('evidence/actual_inputs.csv').decode().splitlines()):inputs[int(x['day']),x['polity'],x['good']]+=D(x['units'])
attr={(int(x['day']),x['polity'],x['commodity']):x for x in csv.DictReader(src.read('evidence/by_market_good.csv').decode().splitlines())}
pre=defaultdict(lambda:D(0))
for d in s:
 for site in d['rows']:
  for k,v in site['input_balance_milli'].items():pre[d['day'],site['polity'],k]+=D(v)/1000
def save(n,rows):
 with (out/n).open('w',newline='') as f:w=csv.DictWriter(f,fieldnames=rows[0].keys());w.writeheader();w.writerows(rows)
cells=[];summary=[]
for i,d in enumerate(s):
 for p,rows in d['macro'].items():
  for g,a in rows.items():
   prev=s[max(0,i-1)]['macro'][p][g];b=attr.get((i,p,g),{})
   ip=inputs[i,p,g]
   previous=prev['inventory']
   cells.append(dict(day=i,polity=p,commodity=g,unit=cat[g]['unit_name_zh'],category=cat[g]['category'],start_public_stock=previous,end_public_stock=a['inventory'],physical_stock_change=a['inventory']-previous,private_prepaid_end=pre[i,p,g],private_prepaid_start=pre[max(0,i-1),p,g],**{k:a[k] for k in ('produced','consumed','demanded','unmet','imports','exports','price_centimes')},formal_output=b.get('formal',''),recipe_output=b.get('workshop',''),resource_output=b.get('resource',''),mine_direct=b.get('direct',''),background_input_debit=ip,public_balance_unclassified=(previous+a['produced']+a['imports']-a['consumed']-a['exports']-ip-a['inventory']) if i else '',note='balance residual is NOT loss; off-market queue/private/industrial/etc not fully observed'))
for g,c in cat.items():
 for i,d in enumerate(s):
  a=[x[g] for x in d['macro'].values()]
  summary.append(dict(day=i,commodity=g,category=c['category'],unit=c['unit_name_zh'],positive_markets=sum(x['inventory']>0 for x in a),market_count=len(a),inventory=sum(x['inventory'] for x in a),**{k:sum(x[k] for x in a) for k in ['produced','consumed','demanded','unmet','imports','exports']},base_daily_units_per_million=c['base_daily_units_per_million'],target_stock_days=c['target_stock_days'],opening_source_class='statistical seed or anonymous linked-throughput replacement; per-center exact branch unavailable' if g!='electricity_service' else 'nonstorable service; zero by rule'))
save('market_stock_flows.csv',cells);save('world_stock_goods.csv',summary);save('nepal_uk_power.csv',[r for r in cells if r['polity'] in ['kingdom_of_nepal','british_isles_1900'] or r['commodity']=='electricity_service'])
(out/'sources.json').write_text(json.dumps({sys.argv[1]:hashlib.sha256(Path(sys.argv[1]).read_bytes()).hexdigest(),sys.argv[2]:hashlib.sha256(Path(sys.argv[2]).read_bytes()).hexdigest()},indent=2))
