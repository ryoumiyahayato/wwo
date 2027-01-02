from tables import *
pre={}; prev={}; cs=defaultdict(Counter); logs=[]; prices={}; yset=set()
for l in open("run/detail.tsv",encoding="utf8"):
 d,tag,v=l.split('\t',2)
 if tag=='Q':
  k,g,px,z=v.split('\t',3);pre[k,g]=float(px)
 if tag=='Y':
  k,g,c,p,q1,*_=v.split('\t')
  if abs(float(p)*1.06-float(q1))<1e-7:yset.add((d,k,g))
 if tag=='G':
  k,g,*p=v.split('\t'); px=float(p[7])
  if d!='0':
   old=prev[k,g]; start=pre[k,g]; r=px/old-1
   c=cs[int(d),g]
   if old!=start:
    c['reset']+=1
    if abs(start-.9*cat[g]['base_price_centimes'])<1e-6:c['to90']+=1
   if r>.0600001:c['over']+=1
   if r<-.0400001:c['below']+=1
   if abs(r-.06)<1e-7:c['six']+=1
   if abs(r+.04)<1e-7:c['four']+=1
   if (d,k,g)in yset and abs(r-.06)>=1e-7:c['different']+=1
   if k.endswith('nicaragua_1900') and g=='vegetable_oil':logs.append((d,old,start,px))
  prev[k,g]=px
print('all',total(cs.values()))
print('most',[(n(g),total(cs[d,g]for d in days))for g in cat if any(cs[d,g]['reset'] for d in days)][:22])
print('nic',logs[:11],logs[-2:])
pickle.dump(cs,open('delta.bin','wb'))