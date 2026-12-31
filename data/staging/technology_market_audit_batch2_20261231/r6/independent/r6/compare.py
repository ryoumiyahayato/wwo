import csv,json,sys,hashlib
from collections import defaultdict,Counter
from decimal import Decimal as D
from pathlib import Path
base,can,out=map(Path,sys.argv[1:4]);out.mkdir(exist_ok=True)
def read(p):return json.loads(p.read_text(),parse_float=D)
def hash(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def save(n,rows):
 with (out/n).open('w',newline='') as f:w=csv.DictWriter(f,fieldnames=list(rows[0]));w.writeheader();w.writerows(rows)
bs=[read(base/f'day{i}.json') for i in range(8)];cs=[read(can/f'day{i}.json') for i in range(8)]
def sources(dir):
 by=defaultdict(lambda:defaultdict(lambda:D(0)));recipes=Counter(); hours=Counter(); err=D(0)
 for ln in (dir/'events.jsonl').open():
  e=json.loads(ln,parse_float=D)
  if not e['day']:continue
  day=int(e['day']);p=e['u'];kind=e['k']
  if kind=='batch':
   for g,q,*_ in e['o']:by[day,p,g][e['src']]+=D(q)
   for g,q,b,a,*_ in e['i']:err=max(err,abs(D(b)-D(a)-D(q)))
   if e['src']=='workshop':recipes[day,e['r']]+=1
   hours[day,p,e['src']]+=D(e['h'])
  elif kind=='direct':by[day,p,e['g']]['direct']+=D(e['q'])
  elif kind=='named':
   for g,q in e['o_milli']:by[day,p,g]['formal']+=D(q)/1000
   hours[day,p,'formal']+=D(e['h'])
 return by,recipes,hours,err
sb,rb,hb,eb=sources(base);sc,rc,hc,ec=sources(can)
market=[];world=[];sites=[];daily=[];errs=[D(0),D(0)]
fields=['inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes'];srcs=['formal','workshop','resource','direct']
for i,(b,c) in enumerate(zip(bs,cs)):
 assert b['day']==c['day']==i and len(b['macro'])==len(c['macro'])==151 and set(b['macro'])==set(c['macro'])
 dayrows=[]
 for p,goods in b['macro'].items():
  assert len(goods)==67 and set(goods)==set(c['macro'][p])
  for g,x in goods.items():
   y=c['macro'][p][g];row=dict(day=i,polity=p,good=g)
   for k in fields:row.update({k+'_before':x[k],k+'_after':y[k],k+'_delta':y[k]-x[k]})
   for k in srcs:
    v=sb[i,p,g][k];w=sc[i,p,g][k];row.update({k+'_before':v,k+'_after':w,k+'_delta':w-v})
   if i:
    errs[0]=max(errs[0],abs(D(x['produced'])-sum(sb[i,p,g].values())));errs[1]=max(errs[1],abs(D(y['produced'])-sum(sc[i,p,g].values())))
   dayrows.append(row)
 market+=dayrows
 for g in sorted(next(iter(b['macro'].values()))):
  a=[r for r in dayrows if r['good']==g];row=dict(day=i,good=g)
  for k in fields[:-1]+srcs:
   for suffix in ['before','after','delta']:row[k+'_'+suffix]=sum(r[k+'_'+suffix] for r in a)
  row.update(price_markets_up=sum(r['price_centimes_delta']>0 for r in a),price_markets_down=sum(r['price_centimes_delta']<0 for r in a),price_markets_equal=sum(r['price_centimes_delta']==0 for r in a))
  world.append(row)
 a={v['site']:v for v in b['rows']};z={v['site']:v for v in c['rows']};assert len(a)==len(z)==625 and a.keys()==z.keys()
 prevs=[{v['site']:v for v in d['rows']} for d in (bs[max(i-1,0)],cs[max(i-1,0)])]
 ar=[]
 for site,x in a.items():
  y=z[site];row=dict(day=i,site=site,polity=x['polity'],recipe=x['recipe'],cash_before=x['cash'],cash_after=y['cash'],batch_before=x['cum_batches']-prevs[0][site]['cum_batches'],batch_after=y['cum_batches']-prevs[1][site]['cum_batches'],stop_before=(x['stop'] or {}).get('reason'),stop_after=(y['stop'] or {}).get('reason'));ar.append(row)
 sites+=ar;daily.append(dict(day=i,active_before=sum(r['batch_before']>0 for r in ar),active_after=sum(r['batch_after']>0 for r in ar),batches_before=sum(r['batch_before'] for r in ar),batches_after=sum(r['batch_after'] for r in ar),site_cash_before=sum(r['cash_before'] or 0 for r in ar),site_cash_after=sum(r['cash_after'] or 0 for r in ar),**{k+'_'+name:sum(v for (d,p,src),v in h.items() if d==i and src==k) for k in ['formal','workshop','resource'] for name,h in [('hours_before',hb),('hours_after',hc)]}))
save('all_market_deltas.csv',market);save('world_good_deltas.csv',world);save('site_deltas.csv',sites);save('day_summary.csv',daily)
save('recipe_actual_workshop_batches.csv',[dict(day=d,recipe=r,before=rb[d,r],after=rc[d,r]) for d,r in sorted(rb.keys()|rc.keys())])
(out/'provenance.json').write_text(json.dumps({'hashes':{name:{p.name:hash(p) for p in list(dr.glob('day*.json'))+[dr/'events.jsonl']} for name,dr in [('baseline',base),('AB',can)]},'max_source_error':[str(x) for x in errs],'max_input_error':[str(eb),str(ec)]},indent=2))
print('counts',len(market),len(world),len(sites),'source max',errs,'input max',eb,ec)
