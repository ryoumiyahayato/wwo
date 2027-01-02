from base import *
print('plants',len(plants),len(set(p[1] for p in plants)))
for d in D:
 r=firm(d);print(d,len(r),Counter(p[7] for p in r))
for j in ['InsufficientWorkingCash','MissingMaterials','OperatorStopped','NegativeMargin','NoFundedDemand']:
 r=[p for p in plants if p[7]==j]
 if not r:continue
 print(j,len(r),len(set(x[1] for x in r)),Counter(x[3] for x in r).most_common(5),Counter(i['good'] for x in r if x[8] for i in x[8]['missing_materials']).most_common(6),sum(bool(x[8] and x[8]['missing_materials']) for x in r),sum(bool(x[8] and x[8]['available_cash']!=None and x[8]['available_cash']<x[8]['required_cash']) for x in r))
 print('worst',Counter(x[1] for x in r).most_common(2))
print('dups',sum(len(p[6])>1 for p in plants))
for d in D:
 print('pop',d,[round(sum(float(r[k]) for r in other['U'] if r[0]==d)) for k in range(2,6)],sum(float(r[-1]) for r in other['N'] if r[0]==d))
print('pop90', [sum(float(r[k]) for r in other['U'] if r[0]>0) for k in range(2,6)])
print('class',[(k,agg(k)) for k in ['invoices','micro','checks','micheck','above','tooHigh','applied','eff','sources','elig','route','offers','queue','amt','full','no','cash','full2','otherfail','book','arr','taxed','arrtax','arrval','fees','tax','val','multileg']])
print('routes',[(k,agg(k)) for k in ['r_'+v for v in ('outside','noStock','noPrice','noRoute','cost','notQueued','book','mixed','full','cash','route')]])
print('shipment',len(trades),len(set(x[3] for x in trades)),len(set(x[1] for x in trades)),len(set(x[2] for x in trades)),sum(1 for x in trades if x[4]<=.001),sum(x[4]<1 for x in trades),max(x[10] for x in trades),max(b[i]['maxage'] for i in days))
print('held',sum(b[d]['held'] for d in days),sum(b[d]['late'] for d in days))
print('taxed',sum(x[7] for x in allr(arrive)),max(x[0]-x[1] for x in allr(arrive)))
for k in range(4):
 r=[x for g in cat for x in arrive[g] if x[5]>0 and (k==0 or k==1 and x[5]>x[6] or k==2 and x[5]<=x[6] or k==3 and x[6]<x[5]<=4*cat[g]['base_price_centimes'])]
 e=[(x[4]/x[5]-1)*100 for x in r];aa=list(map(abs,e))
 print('ref',k,len(r),med(e),med(aa),pct(aa,90),max(aa or [0]),sum(i>10 for i in aa),sum(i>25 for i in aa),sum(i>0 for i in e),sum(i<-10 for i in e))
print('refmax',sorted([(round(100*(x[4]/x[5]-1),3),g,x) for g in cat for x in ar(g)],reverse=True)[:3])
print('bar',sum(z['bar']>0 for g in cat for z in t(g)),sum(z['t_volume']==0 and z['bar']>0 for g in cat for z in t(g)),sum(abs(z['bar']-z['t_volume']-z['t_workshop_internal_excluded'])>.0001 for g in cat for z in t(g)))
print('baronly',[(g,sum(z['t_volume']==0 and z['bar']>0 for z in t(g))) for g in cat if any(z['t_volume']==0 and z['bar']>0 for z in t(g))])
print('barpct',sorted([(ratio(a[g]['t_workshop_internal_excluded'],a[g]['bar']),g) for g in cat],reverse=True)[:8])
print('anomaly',sorted([(abs(z['flowdiff']),g,d) for (d,g),z in stats.items() if goods90(g)],reverse=True)[:6])
print('counters',len(other['C']),Counter((json.loads(r[-1]).get('reason','sold'),r[-2]) for r in other['C']).most_common(10))
print('bank advance',len(other['V']),sum(float(x[2]) for x in other['V']),sum(float(x[3]) for x in other['V']))
loans={l['order']['id']:l for _,s in other['L'] for l in [json.loads(s)]}
print('loans',Counter((x['order']['purpose'],x['closed'],x['personal']!=None if 'personal' in x else False) for x in loans.values()),sum(l['order']['principal'] for l in loans.values()))
print('merchants',Counter(x[1] for x in other['M']))
js=other['J'];print('Js',len(js),sum(int(x[-1])>0 for x in js),sum(int(x[-2])>0 for x in js))
lb={};fcount=Counter()
for d,s in other['F']:
 f=json.loads(s);lst=f.get('lots',{})
 for i,v in lst.items():
  if 'arbitrage' in v:
   lb[i]=v
   if 'Delivered' in v['state']:fcount[i]+=1
print('arbitrage',len(lb),Counter(next(iter(v['state'])) for v in lb.values()),max([len(v['dispatches']) for v in lb.values()]+[0]),fcount.most_common(3),Counter(v['good'] for v in lb.values()).most_common(6))
rs=[x['state']['Sold'] for x in lb.values() if 'Sold' in x['state']]
print('sold',sum(v['net_centimes'] for v in rs),sum(v['net_centimes']<0 for v in rs))
print('Triggers',[(k,agg(k)) for k in ['up','upclip','down','downclip','ceil','floor','hit','dip']])
for g in sorted(cat,key=lambda g:rate(a[g]),reverse=True)[:16]:
 z=a[g]
 print(n(g),round(rate(z),2),[round(z[k]) for k in ['op','hu','iu','xb','def','dry','zeroProd']],top(Counter({k[6:]:v for k,v in z.items() if k.startswith('block_')}),4),top(Counter({k[2:]:v for k,v in z.items() if k.startswith('r_')}),4),top(streak[g],1))
