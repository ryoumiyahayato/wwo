from tables import *
eff={}; tracks=defaultdict(list); econ=Counter(); xbid=Counter(); qty=Counter();hubs=Counter()
for l in open("run/detail.tsv",encoding="utf8"):
 d,tag,v=l.split('\t',2)
 if d=='0':continue
 if tag=='Q':
  k,g,before,paid,op,prev,gap,ref,*_=v.split('\t')
  if float(ref)>float(before) and float(op)>0:eff[int(d),k,g]=float(ref)
 if tag=='G':
  k,g,*p=v.split('\t'); i,prod,dem,cons,unmet,imp,exp,px,paid,op,h,hu,plan,xb,ip,tgt=map(float,p[:16])
  if xb>0:xbid[int(d),k,g]=xb
  if h>0 and g in ['wheat','rice','maize','potatoes','rye','pulses'] and prod>0:
   econ['both']+=1;econ['paid_kg']+=h*cat[g]['unit_mass_kg']
  if op-xb>=.001-1e-8:
   qty[g]+=op-xb
   if paid-exp<.001-1e-8 and i<.001:
    tracks[k,g].append(int(d));econ['dry']+=1;econ['dryvalue']+=(op-xb)*cat[g]['base_price_centimes']
    if op-xb>=1:econ['large']+=1
   if hu>=.001-1e-8 and i>=.001:hubs[g]+=1
print(econ)
print('unfilled_stock',sum(hubs.values()),hubs.most_common(4))
print('xb',len(xbid),len(set((k,g)for d,k,g in xbid)),sum((d+1,k,g)in xbid for d,k,g in xbid))
r=[(g,x) for g in cat for x in arrive[g] if (x[1],x[2],g) in eff]
print('eff',len(eff),len(r),sum(abs(eff[x[1],x[2],g]-x[5])>1e-5 for g,x in r))
for w in [r,[(g,x)for g,x in r if x[3]>=1]]:
 for mode in [0,1]:
  e=[100*((x[4] if not mode else x[9]/x[3])/eff[x[1],x[2],g]-1)for g,x in w];ab=list(map(abs,e)); print(mode,len(e),med(e),med(ab),pct(ab,90),sum(i>10 for i in ab),sum(i>0 for i in e))
print(sorted([(abs(x[4]/x[5]-1),g,x) for g,x in r if x[3]>=1],reverse=True)[:2])
print('all',sum(1 for g in cat if dry(g)>0),sum(usd(g)>=60 for g in cat),sum(1 for g in cat if count(g,'t_volume')>0))
print('top',[(g,q(a[g]['op']),q(a[g]['fund']),q(a[g]['t_volume']),q(a[g]['t_workshop_internal_excluded']),q(a[g]['bprice'])) for g in ['nitrates','steel','jute']])
print('value',[(j,sum(a[g][j]*cat[g]['base_price_centimes'] for g in cat))for j in ['op','fund','openLocal','dom','dem','unmet','q_full','q_cost','q_outside','q_noRoute','q_cash']])
pickle.dump((eff,xbid),open('used.bin','wb'))