from tables import *
heldc=Counter(); lags=[];hset=set();har=[];merged=Counter();lost=Counter();cv=Counter();hj={}
for l in open('run/detail.tsv',encoding='utf8'):
 d,tag,v=l.split('\t',2)
 if tag=='S':
  i,g,dh,ah,h,u,orig,dest=v.split('\t')
  if int(h):heldc[i]+=1;hset.add(i)
  if d=='90':lags.append((90-int(dh)//24,int(h),i,g,int(ah)/24))
 if tag=='D':
  i=v.split('\t',1)[0]
  if i in hset:har.append(i)
 if tag=='G' and d!='0':
  k,g,*p=v.split('\t')
  if g not in ('wheat','oilseeds','livestock','hides','jute','iron_ore','limestone','meat','milk','coal','nitrates','phosphate_guano','fish','bread','flour','natural_rubber','steel'):continue
  i,prod,dem,cons,unmet,imp,exp,px,paid,op,h,hu,plan,xb,ip,tgt=map(float,p[:16])
  z=hj.setdefault((d,g),Counter())
  if op-xb>=.001-1e-8:
   z['def']+=1;z['lost']+=op-xb;z['at']+=i
  else:z['outside']+=i
  if i>0 and prod>0 and i>tgt*(paid+op) and i>0.001:z['overprod']+=1;z['opvolume']+=prod
 if tag=='R':
  k,g,p,ask,ref,*vs=v.split('\t')
  if p=='1' and ref!='inf':
   cv[int(d),k,g]=(float(ask),float(ref))
print('held',len(hset),len(har),heldc.most_common(4),sorted(lags,reverse=True)[:4],sum(h and age>=30 for age,h,*_ in lags),sum(age>=30 for age,h,*_ in lags),sum(age>=60 for age,h,*_ in lags))
print('held still',sum(i in hset for a,h,i,g,m in lags),sum(i in hset and not h for a,h,i,g,m in lags))
for g in cat:
 if ('90',g) in hj:
  print(g,[(k,q(v))for k,v in hj['90',g].items()],sum(hj[str(d),g]['overprod'] for d in days))
print('ref totals',len(cv),sum(y>x and y<=cat[g]['base_price_centimes']*4 for (d,k,g),(x,y)in cv.items()))
for j in range(3):
 for c in range(2):
  rows=[(g,x)for g in cat for x in ar(g)if (not c or x[6]<x[5]<=cat[g]['base_price_centimes']*4) and (not j or j==1 and x[3]>=1 or j==2 and x[3]<1)]
  es=[(x[4]/x[5]-1)*100 for g,x in rows]; ab=list(map(abs,es));print(j,c,len(es),med(es),med(ab),pct(ab,90),sum(x>10 for x in ab),sum(v[9]+v[10]+v[7] for _,v in rows)/sum(v[3]*v[5] for _,v in rows)-1)
print('refs',[(g,len(ar(g)),len(arrive[g]),q(med([abs(x[4]/x[5]-1)*100 for x in ar(g)]))) for g in ['coal','cotton_cloth','fish','salt','nitrates','paper','steel']])
pickle.dump((cv,hj,hset,lags),open('more.bin','wb'))