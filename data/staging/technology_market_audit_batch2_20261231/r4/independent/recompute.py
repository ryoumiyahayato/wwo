#!/usr/bin/env python3
"""Python3 stdlib. Usage: python recompute.py R1-evidence.zip outputdir"""
import csv,json,zipfile,hashlib,sys
from collections import defaultdict,Counter
from pathlib import Path
from decimal import Decimal as D
z=zipfile.ZipFile(sys.argv[1]); out=Path(sys.argv[2]);out.mkdir(exist_ok=True,parents=True)
def sha(b):return hashlib.sha256(b).hexdigest()
def write(name,rows):
 with (out/name).open('w',newline='',encoding='utf-8') as f:
  w=csv.DictWriter(f,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
names=[f'r1-day{d}.json' for d in range(3)]
ds=[json.loads(z.read(n),parse_float=D) for n in names];sites=[{r['site']:r for r in d['rows']} for d in ds]
assert len(set.union(*(set(s) for s in sites)))==625 and all(len(d['rows'])==625 and len(d['macro'])==151 and all(len(goods)==67 for goods in d['macro'].values()) for d in ds)
cells=[];glob=[];gb=defaultdict(list);missing={};inputs=[];nepal=[]
for day in (1,2):
 prior=sites[day-1];cur=sites[day];opening=sites[0]
 capacity=defaultdict(list); active=defaultdict(list);nom=Counter()
 for site,row in cur.items():
  before=prior[site];assert row['method']==before['method'] and row['polity']==before['polity'] and row['installed_outputs']==before['installed_outputs']
  p=row['polity'];n=row['cum_batches']-before['cum_batches'];assert n>=0
  if n and any(not v for v in opening[site]['gate'].values()):
   miss=','.join(sorted(t for t,v in opening[site]['gate'].items() if not v));item=missing.setdefault(site,dict(site=site,polity=p,recipe=row['recipe'],missing_gate=miss,days=[]));item['days'].append(day)
  if n:
   for g in sorted(before['input_balance_milli'].keys()|row['input_balance_milli'].keys()|before['installed_inputs'].keys()):
    a=before['input_balance_milli'].get(g,0);b=row['input_balance_milli'].get(g,0);q=before['installed_inputs'].get(g,0)*n
    inputs.append(dict(day=day,site=site,market=p,good=g,batches=n,before_prepaid_milli=a,after_prepaid_milli=b,net_drop_milli=a-b,nominal_input_milli=q,note='net balance is not a gross receipt; restock/substitution possible'))
  for g,q in before['installed_outputs'].items():
   if q<=0:continue
   capacity[p,g].append(site)
   if n:active[p,g].append(site);nom[p,g]+=D(q*n)/1000
 for p,goods in ds[day]['macro'].items():
  for g,a in goods.items():
   m=D(a['produced']);f=nom[p,g];has=bool(capacity[p,g]);live=bool(active[p,g])
   item=dict(day=day,market=p,good=g,market_reported_units=m,registered_capable_sites=len(capacity[p,g]),registered_running_sites=len(active[p,g]),registered_nominal_units=f,reported_minus_nominal=m-f,reported_in_no_capable_market=m if not has else 0,reported_in_no_running_market=m if not live else 0,imports=a['imports'],exports=a['exports'],opening_stock=ds[day-1]['macro'][p][g]['inventory'],closing_stock=a['inventory'],source_class='no_registered_capable_site' if not has and m else 'no_registered_active_site' if not live and m else 'formal_capability_overlap_not_attribution' if m else 'no_reported_production')
   cells.append(item);gb[day,g].append(item)
   if p=='kingdom_of_nepal':nepal.append(item)
for (day,g),rows in sorted(gb.items()):
 sums={k:sum((D(r[k]) for r in rows),D(0)) for k in ('market_reported_units','registered_nominal_units','reported_minus_nominal','reported_in_no_capable_market','reported_in_no_running_market')}
 total=sums['market_reported_units']
 glob.append(dict(day=day,good=g,**sums,share_without_capable_pct=sums['reported_in_no_capable_market']*100/total if total else '',share_without_running_pct=sums['reported_in_no_running_market']*100/total if total else '',positive_markets=sum(r['market_reported_units']>0 for r in rows)))
write('market_good_day.csv',cells);write('world_good_day.csv',glob);write('nepal.csv',nepal);write('site_prepaid_actual_balances.csv',inputs)
for v in missing.values():v['days']=','.join(map(str,v['days']))
write('distinct_active_missing_gates.csv',list(missing.values()))
print('gate',Counter(r['missing_gate'] for r in missing.values()));print('recipes',Counter(r['recipe'] for r in missing.values()))
for r in glob:
 if r['good'] in ('kerosene','industrial_chemicals','pig_iron','steel'):print(r)
for r in nepal:
 if r['good'] in ('kerosene','industrial_chemicals','pig_iron','steel'):print('NP',r['day'],r['good'],r['market_reported_units'],r['registered_capable_sites'])
(out/'source_sha256.json').write_text(json.dumps({n:sha(z.read(n)) for n in names},indent=2)+'\n')
