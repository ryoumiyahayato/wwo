import csv,json,sys
from collections import Counter,defaultdict
from decimal import Decimal as D
from pathlib import Path
out=Path(sys.argv[2]);r=list(csv.DictReader(open(sys.argv[1])));s=defaultdict(dict)
for x in r:s[x['stage']][x['polity'],x['good']]=x
st=sorted(s);assert len(st)==9 and all(len(s[z])==10117 for z in st)
rows=[]
for k,first in s[st[0]].items():
 row=dict(polity=k[0],good=k[1])
 for name in st:
  a=s[name][k]
  row[name+'_public']=a['public_aggregate'];row[name+'_center']=a['center_sum'];row[name+'_private']=a['factory_balance']
 for i in range(1,len(st)):
  a=s[st[i]][k];b=s[st[i-1]][k];row[st[i]+'_delta_public']=D(a['public_aggregate'])-D(b['public_aggregate']);row[st[i]+'_delta_private']=D(a['factory_balance'])-D(b['factory_balance'])
 rows.append(row)
with (out/'opening_stage_deltas.csv').open('w',newline='') as f:w=csv.DictWriter(f,fieldnames=rows[0].keys());w.writeheader();w.writerows(rows)
for i in range(1,len(st)):
 k=st[i]+'_delta_public'; c=Counter('increase' if x[k]>D('1e-8') else 'decrease' if x[k]<-D('1e-8') else 'same' for x in rows)
 print(st[i],c)
max_center=max(abs(D(x['public_aggregate'])-D(x['center_sum'])) for n in st[1:] for x in s[n].values());print('max center aggregate difference',max_center)
