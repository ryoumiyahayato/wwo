import sys,os,math,json,csv,statistics,pickle,itertools
from collections import Counter,defaultdict
from pathlib import Path
os.chdir(Path(__file__).parent)
globals().update(pickle.load(open('data.bin','rb')))
days=range(1,end+1)
D=[d for d in (1,30,60,90) if d<=end]
def total(rows):
 c=Counter()
 for r in rows:c.update(r)
 return c
a={g:total(stats[d,g] for d in days) for g in cat}
b={d:total(stats[d,g] for g in cat) for d in days}
def ratio(x,y):return 100*x/y if y else 0
def rate(z):return ratio(z['op'],z['fund'])
def q(x):return f'{x:,.3f}'.rstrip('0').rstrip('.')
def t(g):return [stats[d,g] for d in days]
def n(g):return names[g]
def top(c,m=5):return ' '.join(f'{k}={q(v)}' for k,v in c.most_common(m))
def ar(g):return [x for x in arrive[g] if x[5]>0]
def per(x):return f'{x:.2f}%'
def seq(g,k):return [stats[d,g][k] for d in D]
def agg(key):return sum(z[key] for z in a.values())
def allr(k):return [r for v in k.values() for r in v]
def avg(x):return statistics.mean(x) if x else 0
def med(x):return statistics.median(x) if x else 0
def pct(x,i):return sorted(x)[max(math.ceil(len(x)*i/100)-1,0)] if x else 0
def csum(g,k):return sum(z[k] for z in t(g))
def count(g,k):return sum(z[k]>0 for z in t(g))
def usd(g):return max(streak[g].values(),default=0)
def kg(g):return cat[g]['unit_mass_kg']
def dmax(c,g):return max((v for (k,x),v in c.items() if x==g),default=0)
def firm(d):return [r for r in plants if r[0]==d]
def sid(g):return sum(z['fund']>0 and z['op']>=.95*z['fund'] for z in t(g))
def goods90(g):return cat[g]['category']!='local_service'
