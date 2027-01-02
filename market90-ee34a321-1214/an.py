import sys,os,math,json,csv,statistics,pickle,itertools
from collections import Counter,defaultdict
from pathlib import Path
root=Path(__file__).parent
cat={x['commodity_id']:x for x in json.loads(Path('data/alpha/commodity_market_1900.json').read_text(encoding='utf8'))['commodities']}
os.chdir(root)
def sheets(n):
 return list(csv.DictReader(open('run/'+n+'.tsv',encoding='utf8'),delimiter='\t'))
stats={}
prices={}
names={g:x['name_zh'] for g,x in cat.items()}
daily=sheets('daily')
goods=sheets('goods')
tape={(int(x['day']),x['good']):x for x in goods}
end=min(len(daily),len(goods)//67)
other=defaultdict(list)
stops=defaultdict(Counter)
miss=defaultdict(Counter)
seen=Counter()
gaps=defaultdict(Counter)
streak=defaultdict(Counter)
high=Counter()
low=Counter()
ups=Counter()
downs=Counter()
live=Counter()
match=defaultdict(list)
arrive=defaultdict(list)
price={}
plants=[]
trades=[]
examples=defaultdict(list)
priceship={}
due90=defaultdict(list)
chronic=Counter()
firstobs={}
lastobs={}
mins=Counter()
costsamples=[]
def iter90():
 for l in open('run/detail.tsv',encoding='utf8'):
  d,t,*x=l.rstrip('\n').split('\t')
  if int(d)>end:break
  yield int(d),t,x
for d,dayrows in itertools.groupby(iter90(),lambda x:x[0]):
 day=defaultdict(list)
 for _,t,r in dayrows: day[t].append(r)
 for t in 'AWFLCMJNUSV':
  if t!='S': other[t].extend((d,*r) for r in day[t])
 for g in cat:stats[d,g]=Counter()
 for k,g,*y in day['G']:
  if d==0:stats[d,g]['stock']+=float(y[0])
 if d==0:continue
 if d%10==0:print('Day',d,flush=True)
 for i in day['K']:
  a,b,c,h=i
  stats[int(a),b]['bar']=float(c)
  stats[int(a),b]['bprice']=float(h)
 for firm,unit,recipe,capacity,batches,out,stop,acct in day['P']:
  n=int(batches);m=json.loads(stop);o=json.loads(out);reason=m['reason'] if m else ('Run' if n else 'Other')
  a=m and m['assessment']
  materials=[x['good'] for x in a['missing_materials']] if a else []
  plants.append((d,firm,unit,recipe,int(capacity),n,o,reason,a,acct))
  for g,q in o.items():
   z=stats[d,g];z['all']+=1;z['run']+=int(n>0);z['batches']+=n;z['factory']+=n*q/1000
   stops[g][reason]+=1
   if reason=='MissingMaterials':miss[g].update(materials)
 for g,*classes in day['H']:
  z=stats[d,g]
  c=list(map(int,classes));z['invoices']+=sum(v>0 for v in c);z['micro']+=c.count(1);z['smallholder']+=c[1]/1000
  z['checks']+=1;z['micheck']+=int(sum(c)==1)
 Z={(k,g):list(map(float,x)) for k,g,*x in day['Z']}
 for key in due90:due90[key]=[(eta,qty) for eta,qty in due90[key] if eta>d*1440]
 Q={(k,g):list(map(float,x)) for k,g,*x in day['Q']}
 R={(k,g):list(map(float,x)) for k,g,p,*x in day['R'] if p=='0'}
 P={(k,g):list(map(float,x)) for k,g,p,*x in day['R'] if p=='1' and x[1]!='inf'}
 X={(k,g):list(map(int,x)) for k,g,*x in day['X']}
 Y={(k,g):list(map(float,x)) for k,g,*x in day['Y']}
 B=defaultdict(set)
 for k,g,o,m,b,f in day['B']:B[k,g].add('margin' if float(m)<=0 else 'resource')
 I=defaultdict(set)
 for k,g,j,v,*x in day['I']:I[k,g].add(j)
 for a,b,g,units,val,fare,cost,bid,eta,legs,agg in day['T']:
  u=float(units);v=int(val);f=int(fare);c=int(cost);j=int(legs)
  z=stats[d,g];z['lots']+=1;z['multileg']+=j>1;z['qty']+=u;z['val']+=v;z['fees']+=f;z['tax']+=c-v-f
  trades.append((d,a,b,g,u,v,f,c,float(bid),int(eta),j,int(agg)))
  if (b,g) in P:
   pre,ref=P[b,g][:2]
   accepted=ref>pre and ref<=cat[g]['base_price_centimes']*4
   match[g].append((d,b,a,u,c/u,ref,pre,accepted,v/u,f/u))
  due90[b,g].append((int(eta),u))
  priceship[d,b,g]=P.get((b,g),[0,0])[:2]
 for id,k,g,units,val,fare,tax,dh in day['D']:
  u=float(units);v=int(val);f=int(fare);tx=int(tax);dd=int(dh)//24
  z=stats[d,g];z['arr']+=1;z['arrqty']+=u;z['arrtax']+=tx;z['taxed']+=tx>0;z['arrval']+=v+f
  pre,ref=priceship.get((dd,k,g),(0,0))
  arrive[g].append((d,dd,k,u,(v+f+tx)/u,ref,pre,tx,id,v,f))
 for id,g,dh,ah,h,u,a,b in day['S']:
  z=stats[d,g];z['transit']+=1;z['moving']+=float(u);z['held']+=int(h);z['late']+=int(ah)<=24*d
  z['maxage']=max(z['maxage'],d-int(dh)//24)
  z['intl']+=a!=b
 for k,g,*y in day['G']:
  key=k,g;z=stats[d,g]
  stock,prod,dem,cons,unmet,imp,exp,px,paid,op,h,hu,plan,xb,ip,target=map(float,y[:16])
  for label,v in zip('stock prod dem cons unmet imp exp paid op h hu plan xb'.split(),[stock,prod,dem,cons,unmet,imp,exp,paid,op,h,hu,plan,xb]):z[label]+=v
  z['iu']+=max(0,op-hu-xb)
  z['localOpen']+=op>0.000001
  z['unpaid']+=max(0,unmet-hu)
  z['overbid']+=max(0,hu-unmet)
  if stock>0 and unmet>0:z['left']+=min(stock,unmet)
  if key not in Q:continue
  before,traded,opens,prev,gap,ref,inv,pr,im,free=Q[key]
  z['free']+=free
  if ref>0:z['applied']+=1;z['eff']+=opens>0 and ref>before; z['refsum']+=ref/before
  if key in P:
   posted,quote=P[key][:2]
   if quote>posted:z['above']+=1;z['tooHigh']+=quote>cat[g]['base_price_centimes']*4
  if key in Y:
   change,old,new,floor,ceiling=Y[key]
   if change>=.06:
    z['upclip']+=1
    if abs(new-old*1.06)<1e-7:z['up']+=1;ups[key]+=1
   if change<=-.04:
    z['downclip']+=1
    if abs(new-old*.96)<1e-7:z['down']+=1;downs[key]+=1
   if new>=ceiling and change>0:
    z['ceil']+=1;high[key]+=1
    if old<ceiling:z['hit']+=1
   if new<=floor and change<0:
    z['floor']+=1;low[key]+=1
    if old>floor:z['dip']+=1
  local=hu+max(0,op-hu-xb)
  short=local>=.001-1e-8 and paid-exp<.001-1e-8 and stock<.001
  live[key]=live[key]+1 if short else 0
  if short:
   streak[g][k]=max(streak[g][k],live[key]);z['dry']+=1
  if local>=.001-1e-8:
   z['def']+=1
   reasons=I[key]|B[key]
   for j in reasons:z['block_'+j]+=1
   if not reasons:z['absent']+=1
   if pr==0:z['zeroProd']+=1
   if stock>=.001:z['still']+=1
   if key in R:
    posted,_,need,inc,src,elig,route,offers=R[key]
    if src==0:reason='noStock'
    elif elig==0:reason='noPrice'
    elif route==0:reason='noRoute'
    elif offers==0:reason='cost'
    elif key not in X:reason='notQueued'
    else:
     n,amt,full,no,cash,full2,otherfail,book=X[key]
     if book:reason='book'
     elif cash+full+full2+no==0:reason='mixed'
     elif full+full2>0:reason='full'
     elif cash:reason='cash'
     else:reason='route'
   elif key in Z:
    reason='enroute'
    if due90[key] and min(v[0] for v in due90[key])>(d+2)*1440 and sum(u for eta,u in due90[key])>=Z[key][0]-1e-8:
     z['remote']+=1
     if len(costsamples)<1000:costsamples.append((d,k,g,local,stock,Z[key],min(v[0] for v in due90[key])/1440))
   else:reason='outside'
   z['r_'+reason]+=1;z['q_'+reason]+=local
   gaps[g][k]+=local
   if local>=1 and len(examples[g,reason])<8:examples[g,reason].append((d,k,local,stock,pr,px,reasons,X.get(key),R.get(key)))
  if key in X:
   for label,v in zip('queue amt full no cash full2 otherfail book'.split(),X[key]):z[label]+=v
  if key in R:
   for label,v in zip('sources elig route offers'.split(),R[key][-4:]):z[label]+=v
  if stock>0 and ip>px+1e-6:z['premium']+=1
  if stock>0 and paid+op<.001:z['idleStock']+=stock
  if d==1:firstobs[key]=stock
  if d>=end-29:mins[key]+=paid+op
  if stock>=.001 and paid+op<.001 and abs(pr)+imp+exp<.001:chronic[key]+=1
  lastobs[key]=stock
 for g in cat:
  z=stats[d,g]
  for label,x in tape[d,g].items():
   try:z['t_'+label]=float(x)
   except:pass
  z['fund']=z['paid']+z['op']
  z['net']=z['prod']-z['dem']-z['t_factory_net']-z['t_workshop_internal_excluded']-z['iu']
  z['dom']=z['fund']-z['exp']-z['xb']
  z['openLocal']=z['op']-z['xb']
  z['invdelta']=z['stock']-stats[d-1,g]['stock']
  z['flowdiff']=z['invdelta']-(z['prod']+z['imp']-z['exp']-z['cons']-z['t_factory_net']-z['t_workshop_internal_excluded']-z['t_spot']+z['t_resale'])
data={n:globals()[n] for n in 'costsamples firstobs lastobs mins chronic end cat names stats tape daily other stops miss gaps streak high low ups downs match arrive plants trades examples'.split()}
pickle.dump(data,open('data.bin','wb'),protocol=5)
