from pathlib import Path
from collections import defaultdict
import csv,json,hashlib,zipfile
base=Path(__file__).resolve().parent;e=base/'evidence'
cat={o['commodity_id']:o for o in json.load(open(base/'repo/data/alpha/commodity_market_1900.json'))['commodities']}
cats={'industrial_intermediate','mass_manufacture','capital_good','military_good'}
# Exact neutral comparison in constant catalogue valuation and model gross transport tonnes. Not GDP or profit.
a=defaultdict(lambda:defaultdict(float))
for o in csv.DictReader(open(e/'by_good.csv')):
 g=cat[o['commodity']];day=int(o['day'])
 for group,take in [('four_pointed',g['commodity_id'] in {'kerosene','industrial_chemicals','pig_iron','steel'}),('four_catalogue_categories',g['category'] in cats)]:
  if not take:continue
  for k in ['formal','workshop','resource','direct','recorded']:
   for tag,weight in [('gross_transport_tonnes',g['unit_mass_kg']/1000),('constant_catalogue_centimes',g['base_price_centimes'])]:
    a[day,group,tag][k]+=float(o[k])*weight
with open(e/'defined_industrial_totals.csv','w') as fp:
 w=csv.writer(fp);w.writerow(['day','scope','metric','formal','workshop','resource','direct','recorded','anonymous_workshop_pct'])
 for (d,g,m),r in sorted(a.items()):w.writerow([d,g,m,*[r[k] for k in ['formal','workshop','resource','direct','recorded']],100*r['workshop']/r['recorded'] if r['recorded'] else None])
