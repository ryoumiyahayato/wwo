#!/usr/bin/env python3
"""Compare actual R1 observer output folders; missing repeat files are explicitly unmeasured."""
import argparse,hashlib,json
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('baseline',type=Path);p.add_argument('repeat',type=Path);a=p.parse_args()
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def load(path):return json.loads(path.read_text())
res={'files':{},'days':[]}
for name in ['r1-method-boundaries.json','r1-day0.json','r1-day1.json','r1-day2.json','r1-day2-restored.json','r1-industrial-world.wwob']:
 x,y=a.baseline/name,a.repeat/name
 res['files'][name]={'baseline_sha256':sha(x),'repeat_sha256':sha(y) if y.is_file() else None,'exact':sha(x)==sha(y) if y.is_file() else None}
for d in range(3):
 name=f'r1-day{d}.json';x=load(a.baseline/name);y=load(a.repeat/name) if (a.repeat/name).is_file() else None
 summary={'day':d,'facility_count':len(x['rows']),'markets':len(x['macro']),'repeat_available':y is not None,'baseline_shipment_and_recent_arrivals_count':len(x['shipments_and_latest_arrivals']),'samples':[]}
 if y is not None:
  summary['whole_facility_rows_equal']=x['rows']==y['rows'];summary['whole_shipments_recent_arrivals_equal']=x['shipments_and_latest_arrivals']==y['shipments_and_latest_arrivals'];summary['metrics']={}
  for m in ['produced','demanded','consumed','inventory','imports','exports','unmet','price_centimes']:
   rows=[(p,g,r[m],y['macro'][p][g][m]) for p,goods in x['macro'].items() for g,r in goods.items()];bad=[v for v in rows if v[2]!=v[3]];summary['metrics'][m]={'compared':len(rows),'different':len(bad),'max_abs_diff':max((abs(r[3]-r[2]) for r in bad),default=0),'examples':bad[:5]}
 for site,goods in [('site:tata_empress_mills',['cotton_cloth','raw_cotton','coal']),('site:standard_oil_nj',['kerosene','crude_petroleum','industrial_chemicals']),('site:basf',['industrial_chemicals','machinery'])]:
  r=next(z for z in x['rows'] if z['site']==site);polity=r['polity'];summary['samples'].append({'site':site,'baseline':r,'repeat':next(z for z in y['rows'] if z['site']==site) if y else None,'market':{g:{'baseline':x['macro'][polity][g],'repeat':y['macro'][polity][g] if y else None} for g in goods}})
 res['days'].append(summary)
print(json.dumps(res,ensure_ascii=False,indent=2))
