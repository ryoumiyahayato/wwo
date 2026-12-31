#!/usr/bin/env python3
# Run python seven_day.py outputdir path/to/stock_snapshot_day0.json ... day7.json
import json,csv,sys,hashlib
from pathlib import Path
from collections import defaultdict
from decimal import Decimal as D
out=Path(sys.argv[1]);out.mkdir(parents=True,exist_ok=True)
files=[Path(p) for p in sys.argv[2:]]
days=sorted((json.loads(p.read_bytes(),parse_float=D) for p in files),key=lambda d:d['day'])
assert [d['day'] for d in days]==list(range(len(days)))
r=[];world=[];plants=[]
for d in days:
 day=d['day'];assert len(d['macro'])==151 and all(len(g)==67 for g in d['macro'].values())
 before=days[max(0,day-1)]
 for p,market in d['macro'].items():
  for g,a in market.items():r.append(dict(day=day,polity=p,commodity=g,opening_stock=before['macro'][p][g]['inventory'],**a))
 for g in sorted(next(iter(d['macro'].values()))):
  a=[v[g] for v in d['macro'].values()]
  world.append(dict(day=day,commodity=g,positive_stock=sum(x['inventory']>0 for x in a),**{k:sum(x[k] for x in a) for k in ['inventory','produced','consumed','demanded','unmet','imports','exports']}))
 prev={r['site']:r for r in before['rows']}
 for row in d['rows']:
  old=prev.get(row['site'],{})
  plants.append(dict(day=day,site=row['site'],polity=row['polity'],recipe=row['recipe'],method=row['method'],batches_day=row['cum_batches']-old.get('cum_batches',0),cash_centimes=row.get('cash'),cash_change_centimes=(row['cash']-old['cash']) if row.get('cash') is not None and old.get('cash') is not None else '',private_prepaid_milli=json.dumps(row['input_balance_milli'],sort_keys=True),stop_reason=(row.get('stop') or {}).get('reason','')))
def save(name,rows):
 with (out/name).open('w',newline='') as f:w=csv.DictWriter(f,fieldnames=rows[0].keys());w.writeheader();w.writerows(rows)
save('full_market_days.csv',r);save('world_good_days.csv',world);save('sites_day.csv',plants);save('focused_markets.csv',[v for v in r if v['polity'] in {'kingdom_of_nepal','british_isles_1900'} or v['commodity']=='electricity_service'])
(out/'hashes.json').write_text(json.dumps({p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in files},indent=2))
print('days',len(days),'market cells',len(r),'site-day rows',len(plants))
