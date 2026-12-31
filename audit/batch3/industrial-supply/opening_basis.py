"""Extract unscaled physical demand BEFORE the first checkout; do not confuse it with orders."""
from pathlib import Path
from collections import defaultdict
import hashlib, json, csv, sys, math
root,out=map(Path,sys.argv[1:3])
source=root/'opening-r5/revalue-events.jsonl'; base=json.load((root/'opening-r5/09_carried_orders.json').open())['local']
with source.open() as f: data=[r for l in f if (r:=json.loads(l))['k']=='opening_revalue' and r['g']=='kerosene']
by_center={a['c']:a for a in data}
assert len(data)==len(by_center)
assert all(math.isclose(a['rate']*a['days'],a['new'],abs_tol=1e-9) for a in data)
assert all(base[c]['residents']==base[c]['goods']['kerosene']['inventory']==0 for c in base.keys()-by_center.keys())
with (out/'kerosene_opening_basis.csv').open('w',newline='') as f:
 w=csv.writer(f,lineterminator="\n"); w.writerow(['polity','market_center','served_opening_residents','physical_t_per_day_before_wallet','stock_days_parameter','industry_factor','before_estimate_t','after_estimate_t'])
 for a in sorted(data,key=lambda r:r['c']):w.writerow([a['u'],a['c'],base[a['c']]['residents'],a['rate'],a['days'],a['factor'],a['old'],a['new']])
with source.open('rb') as f: print('source SHA256',hashlib.file_digest(f,'sha256').hexdigest())
print('centres,zero-resident bypass,unscaled t/d',len(data),len(base)-len(data),sum(a['rate'] for a in data))
