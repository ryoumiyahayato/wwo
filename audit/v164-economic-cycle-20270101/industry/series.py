"""Seven-day (or shorter) V164 industrial trajectory, and optional matched candidate comparison.
Read day JSON plus CYCLE_OUTPUT rows from a single closed baseline/candidate observation.
Never add unlike SKU outputs; count staffed posts once per physical site-day.
"""
from pathlib import Path
from decimal import Decimal as D
from collections import Counter,defaultdict
import argparse,json,csv
def dump(path,fields,rows):
    with path.open('w',newline='',encoding='utf-8') as f:
        w=csv.DictWriter(f,fields);w.writeheader();w.writerows(rows)
def sha(p):
    import hashlib
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def load(root,n):
    state={}; output=defaultdict(Counter); labor={}; inp={}
    prov=root/'run-provenance.json'
    if prov.exists():inp['provenance']=json.loads(prov.read_text())
    for d in range(1,n+1):
        filename=root/f'd{d}.json'
        with filename.open() as f:x=json.load(f)
        assert x['day']==d and x['minute']==1440*d
        assert x['cash_difference_centimes']==x['credit_difference_centimes']==0
        inp[filename.name]=sha(filename)
        for p in x['plants']:
            k=d,p['firm'];assert k not in state
            batches=p['actual_daily_batches'];reason=(p.get('stop') or {}).get('reason')
            assert (batches>0)==(not reason)
            state[k]={'batches':batches,'posts':p['last_staffed'] if batches else 0,'lifetime':p['lifetime_batches'],
                    'recipe':p['recipe'],'center':p['center'],'reason':reason or 'produced'}
    with (root/'run.stderr').open() as f:
        for s in f:
            if not s.startswith('CYCLE_OUTPUT '):continue
            x=json.loads(s[13:]);d,r=divmod(x['minute'],1440)
            if d>n:continue
            k=d,x['firm']
            site=state[k];assert r==0 and site['batches']==x['batches'] and site['posts']==x['actual_posts']
            g=x['good'];qty=x['quantity_milli'];assert qty>0 and g not in output[k];output[k][g]=qty
            hours=tuple(D(str(x[t])) for t in ['plant_hours','supplier_hours'])
            assert labor.setdefault(k,hours)==hours
    assert {k for k in state if state[k]['batches']>0}==set(output)
    return state,output,labor,inp
def rows(typ,st,out,lab,n):
    ids=sorted({i for _,i in st});firmrows=[];summ=[];grows=[]
    for i in ids:
        pattern=''.join('+' if st.get((d,i),{}).get('batches') else '-' if (d,i) in st else '.' for d in range(1,n+1))
        x=next(st[d,i] for d in range(1,n+1) if (d,i) in st)
        firmrows.append(dict(run=typ,firm=i,recipe=x['recipe'],center=x['center'],trajectory=pattern,
            days_active=pattern.count('+'),returned_after_idle='-+' in pattern,
            d1_later_idle=pattern.startswith('+') and '+' not in pattern[1:]))
    for d in range(1,n+1):
        a=[(i,x) for (j,i),x in st.items() if j==d];flows=defaultdict(Counter)
        sums=Counter()
        for i,x in a:
            if d>1 and (d-1,i) in st:
                assert x['lifetime']-st[d-1,i]['lifetime']==x['batches']
            sums['sites']+=1;sums['active']+=x['batches']>0;sums['batches']+=x['batches'];sums['on_shift_posts']+=x['posts']
            sums['plant_hours']+=lab.get((d,i),(0,0))[0];sums['supplier_hours']+=lab.get((d,i),(0,0))[1]
            sums['NoFundedDemand']+=x['reason']=='NoFundedDemand'
            for g,v in out.get((d,i),{}).items():
                flows[g]['actual_milli']+=v;flows[g]['producers']+=1
        summ.append(dict(run=typ,day=d,**sums))
        for g,v in sorted(flows.items()):grows.append(dict(run=typ,day=d,good=g,**v))
    return firmrows,summ,grows
def main():
    p=argparse.ArgumentParser();p.add_argument('baseline',type=Path);p.add_argument('out',type=Path);p.add_argument('--candidate',type=Path);p.add_argument('--days',type=int,default=7)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=True);runs=[('baseline',a.baseline)]+([('candidate',a.candidate)] if a.candidate else [])
    allrows=[[],[],[]]; sources={}; states={}
    for typ,root in runs:
        st,out,lab,inp=load(root,a.days);sources[typ]=inp;states[typ]=st,out
        for acc,row in zip(allrows,rows(typ,st,out,lab,a.days)):acc.extend(row)
    for name,z in zip(['trajectory','daily','output_by_sku'],allrows):
        dump(a.out/f'{name}.csv',list(z[0]),z)
    if a.candidate:
        before,bo=states['baseline'];after,ao=states['candidate']; delta=[]
        for k in sorted(before.keys()|after.keys()):
            d,i=k;b=before.get(k,{});c=after.get(k,{})
            if not b or not c or (b!=c or bo.get(k)!=ao.get(k)):
                delta.append(dict(day=d,firm=i,before_reason=b.get('reason','outside'),after_reason=c.get('reason','outside'),
                   before_batches=b.get('batches'),after_batches=c.get('batches'),before_posts=b.get('posts'),after_posts=c.get('posts'),
                   before_outputs_milli=json.dumps(bo.get(k,{}),sort_keys=True),after_outputs_milli=json.dumps(ao.get(k,{}),sort_keys=True)))
        dump(a.out/'changed_sites.csv',['day','firm','before_reason','after_reason','before_batches','after_batches','before_posts','after_posts','before_outputs_milli','after_outputs_milli'],delta)
    (a.out/'sources.json').write_text(json.dumps(sources,indent=2,ensure_ascii=False))
if __name__=='__main__':main()
