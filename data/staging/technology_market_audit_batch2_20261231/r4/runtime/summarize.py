import json,csv,collections,sys,hashlib,zipfile,gzip,shutil
from pathlib import Path
root=Path(__file__).resolve().parent
outdir=Path(sys.argv[1]);trace=Path(sys.argv[2]);days=list(map(int,sys.argv[3:]))
class State:
 def __init__(self): self.cols=collections.Counter()
series=collections.defaultdict(State); globalgoods=collections.defaultdict(State); nepal=[]; receipts=collections.Counter(); ctr=collections.Counter(); anomaly=[];max_phys_err=0; sources=collections.defaultdict(State)
for line_no,line in enumerate(trace.open(),1):
 e=json.loads(line); d=int(e['day']);u=e['u'];c=e['c'];kind=e['k'];ctr[d,kind]+=1
 if d not in days:continue
 if kind=='batch':
  for g,q,b,a,v,k in e['i']:
   err=abs(b-a-q);max_phys_err=max(err,max_phys_err)
   if err>1E-7:anomaly.append([line_no,g,q,b,a,err])
   receipts[d,u,c,k,g]+=q
  src=e['src'];r=e['r'] or 'generic';products=[o[0] for o in e['o']]
  for g,q,s,b,a,v in e['o']:
   series[d,u,g].cols[src]+=q;sources[d,u,c,r,g].cols[src]+=q
  if u=='kingdom_of_nepal' and set(products)&{'kerosene','industrial_chemicals','pig_iron','steel'}:nepal.append({'line':line_no,**e})
 elif kind=='direct':
  series[d,u,e['g']].cols['direct']+=e['q'];sources[d,u,c,'direct_to_plant',e['g']].cols['direct']+=e['q']
 elif kind=='named':
  for g,q in e['o_milli']:
   series[d,u,g].cols['formal']+=q/1000;sources[d,u,c,'registered_receipts',g].cols['formal']+=q/1000
cols=['formal','workshop','resource','direct'];agg={};unitrows=[]
markets=[]
for day in days:
 data=json.load(open(outdir/f'day{day}.json')); assert len(data['macro'])==151
 maxerr=0
 for u,goods in data['macro'].items():
  for g,obs in goods.items():
   t=series[day,u,g].cols; s=sum(t.values());delta=obs['produced']-s;maxerr=max(maxerr,abs(delta));markets.append([day,u,g,*[t[k] for k in cols],obs['produced'],delta,obs['imports'],obs['exports'],obs['inventory']])
   o=globalgoods[day,g].cols
   for k in cols:o[k]+=t[k]
   o['recorded']+=obs['produced']
 for d,g in sorted(globalgoods):
  if d!=day:continue
  z=globalgoods[d,g].cols
  unitrows.append([day,g,*[z[k] for k in cols],z['recorded'],sum(z[k] for k in cols)-z['recorded'],100*z['workshop']/z['recorded'] if z['recorded'] else None])
 agg[day]={'max_market_good_error':maxerr,'market_good_count':sum(len(gs) for gs in data['macro'].values()),'sample':{g:globalgoods[day,g].cols for g in ['kerosene','industrial_chemicals','pig_iron','steel','coal','railway_equipment','machinery','electricity_service']}}
def csvwrite(name,head,rows):
 with open(outdir/name,'w') as f:
  w=csv.writer(f);w.writerow(head);w.writerows(rows)
csvwrite('by_market_good.csv',['day','polity','commodity',*cols,'recorded','recorded_minus_attributed','imports','exports','inventory'],markets)
csvwrite('by_good.csv',['day','commodity',*cols,'recorded','attributed_minus_recorded','workshop_pct'],unitrows)
csvwrite('actual_inputs.csv',['day','polity','center','kind','good','units'],[(*k,v) for k,v in sorted(receipts.items())])
csvwrite('by_center_recipe_output.csv',['day','polity','center','recipe','good',*cols],[(*k,*[x.cols[c] for c in cols]) for k,x in sorted(sources.items())])
(outdir/'nepal_events.json').write_text(json.dumps(nepal,ensure_ascii=False,indent=1))
(outdir/'attribution.json').write_text(json.dumps({'run':agg,'max_input_withdrawal_error':max_phys_err,'unreconciled_input_count':len(anomaly),'unreconciled_input_examples':anomaly[:10],'events':{str(k):v for k,v in ctr.items()}},indent=2))
print((outdir/'attribution.json').read_text())
