import csv,collections,json,sys
from pathlib import Path
root=Path(__file__).resolve().parent; cand=root/'evidence-r6'; end=int(sys.argv[1])
source=root/'r5combined'
fields=['inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes']
cat={r['commodity_id']:r for r in json.load(open(root/'repo/data/alpha/commodity_market_1900.json'))['commodities']}
rows=[]; goods=[]; site_rows=[];daily=[]
for day in range(end+1):
 a=json.load(open(source/f'day{day}.json')); b=json.load(open(cand/f'day{day}.json'))
 assert set(a['macro'])==set(b['macro'])
 totals=collections.defaultdict(lambda:[0.,0.]);counts=collections.Counter()
 for u,gs in a['macro'].items():
  assert set(gs)==set(b['macro'][u])
  for g,x in gs.items():
   y=b['macro'][u][g]; row=[day,u,g]
   for k in fields:
    old=x[k];new=y[k];row += [old,new,new-old]
    totals[g,k][0]+=old;totals[g,k][1]+=new
   rows.append(row); counts[g]+=1
 for g,n in sorted(counts.items()):
  row=[day,g,cat[g]['category'],cat[g]['unit_mass_kg'],n]
  for k in fields:
   x,y=totals[g,k]
   if k=='price_centimes':x/=n;y/=n
   row+=[x,y,y-x]
  goods.append(row)
 sites1={x['site']:x for x in a['rows']};sites2={x['site']:x for x in b['rows']}
 for site in sorted(sites1.keys()|sites2.keys()):
  x=sites1.get(site,{});y=sites2.get(site,{});site_rows.append([day,site,x.get('polity') or y.get('polity'),x.get('recipe') or y.get('recipe'),x.get('last_batches'),y.get('last_batches'),x.get('cash'),y.get('cash'),(x.get('stop') or {}).get('reason'),(y.get('stop') or {}).get('reason')])
 daily.append([day,len(sites1),len(sites2),sum(x['last_batches']>0 for x in a['rows']),sum(x['last_batches']>0 for x in b['rows']),len(a['shipments_and_latest_arrivals']),len(b['shipments_and_latest_arrivals'])])
def w(name,h,rows):
 with open(cand/name,'w') as f:
  t=csv.writer(f);t.writerow(h);t.writerows(rows)
hf=[f+'_'+suffix for f in fields for suffix in ('baseline','candidate','delta')]
w('comparison_market_goods.csv',['day','polity','good']+hf,rows);w('comparison_world_goods.csv',['day','good','category','unit_mass_kg','market_count']+hf,goods);w('comparison_formal_sites.csv',['day','site','polity','recipe','baseline_batches','candidate_batches','baseline_cash','candidate_cash','baseline_stop','candidate_stop'],site_rows)
w('comparison_day_counts.csv',['day','baseline_site_count','candidate_site_count','baseline_active_sites','candidate_active_sites','baseline_transit_plus_recent_count','candidate_transit_plus_recent_count'],daily)
