"""Reconcile original producer IDs across two official V164 daily closes.
Usage: python transitions.py D1.wwob D2.wwob OUTPUT_DIR [--roster roster.jsonl] [--outputs output.jsonl]
roster rows: firm, recipe, center, goods (list of declared output SKUs). Optional day.
output rows: day, firm, good, milli (committed output, in thousandths of the SKU's own unit).
With --outputs only a complete site-level production trace is accepted.
"""
from pathlib import Path
import csv, json, argparse
from collections import defaultdict, Counter
from wwob_enterprises import read


def data(p):
    d = read(p)['enterprises']
    if isinstance(d, list) and len(d) == 1 and isinstance(d[0], dict): d = d[0]
    def tab(k):
        v = d.get(k, {})
        assert isinstance(v, dict), f'{k}: not a table'
        return v
    b,t,s,c = [tab(k) for k in ('industry_daily_batches','industry_daily_stops','industry_staffed_positions','industry_batches')]
    assert b.keys().isdisjoint(t), 'actives and stops overlap'
    assert b or t, 'no closing tables found'
    days = {x['day'] for x in t.values()}
    assert len(days) == 1, 'need exactly one stop date'
    day, = days
    assert all(isinstance(x,int) and x>0 for x in b.values())
    assert all(s.get(i,0)>0 and c.get(i,0)>=n for i,n in b.items()), 'on-shift sites require actual staff and cumulative production'
    return day,b,t,s,c

def jlines(path):
    if path is not None:
        with path.open(encoding='utf-8-sig') as f:
            yield from (json.loads(s) for s in f if s.strip())

def save(p,keys,rows):
    with p.open('w',encoding='utf-8',newline='') as f:
        w=csv.DictWriter(f,keys);w.writeheader();w.writerows(rows)

def j(obj):
    return json.dumps(obj,ensure_ascii=False,sort_keys=True,separators=(',',':'))

def main():
    a=argparse.ArgumentParser(description=__doc__)
    a.add_argument('first',type=Path);a.add_argument('second',type=Path);a.add_argument('outdir',type=Path)
    a.add_argument('--roster',type=Path);a.add_argument('--outputs',type=Path)
    args=a.parse_args(); trace={}; roster={}
    A,B=[data(p) for p in [args.first,args.second]]
    assert B[0]==A[0]+1
    for row in jlines(args.roster):
        k=(row.get('day'),row['firm'])
        assert k not in roster, k
        roster[k]=row
    for row in jlines(args.outputs):
        k=(row['day'],row['firm'])
        flow=trace.setdefault(k,Counter())
        n=row['milli']
        assert isinstance(n,int) and n>0
        flow[row['good']]+=n
    groups=defaultdict(Counter); goods=defaultdict(Counter); sites=[]; checks={}
    slices=[]
    for day,b,t,s,c in (A,B):
        ids=b.keys() | t.keys(); slices.append(ids)
        if args.outputs: assert {i for d,i in trace if d==day}==b.keys(), f'incomplete or misattributed output tape day {day}'
        checks[str(day)]={'plants':len(ids),'active':len(b),'inactive':len(t),'batches':sum(b.values()),
            'on_shift_posts':sum(s[i] for i in b),'reasons':dict(sorted(Counter(x['reason'] for x in t.values()).items()))}
    for firm in sorted(slices[0]|slices[1]):
        cell=[]; site={'firm':firm}; gdata=[]
        for ix,(day,b,t,s,c) in enumerate([A,B],1):
            present=firm in slices[ix-1]; has=firm in b; tag=('on' if has else 'off') if present else 'outside'
            cell.append(tag)
            r=roster.get((day,firm),roster.get((None,firm),{}))
            stop=t.get(firm,{}); q=stop.get('assessment') or {}
            active=int(has); n=b.get(firm); posts=s.get(firm) if has else None; reason=stop.get('reason')
            center=q.get('center') or r.get('center'); recipe=r.get('recipe'); outputs=trace.get((day,firm),{})
            cc=q.get('available_cash'); labor=q.get('labor_batches'); margin=q.get('replacement_margin')
            limits=';'.join(name for name,yes in [
                ('no_commission',q.get('commissioned_batches')==0),('materials',bool(q.get('missing_materials'))),
                ('labor',labor is not None and labor<=0),('nonpositive_margin',margin is not None and margin<=0),
                ('gross_cash',cc is not None and q.get('required_cash') is not None and cc<q['required_cash']),
                ('rounding',q.get('rounded_surplus') is not None and q['rounded_surplus']<0)] if yes)
            if has: assert reason is None
            if present and not has: assert reason
            p=f'd{ix}_'
            site.update({p+'status':tag,p+'day':day,p+'recipe':recipe,p+'declared_outputs':j(r['goods']) if r.get('goods') is not None else None,
                p+'center':center,p+'batches':n,p+'actual_posts':posts,
                p+'actual_outputs_milli':j(outputs) if outputs else None,
                p+'stop':reason,p+'commission_batches':q.get('commissioned_batches'),p+'co_constraints':limits if q else None,
                p+'quote':j(q) if q else None})
            gdata.append((str(ix),center,recipe,r.get('goods'),present,active,n,posts,reason,outputs,limits))
        if firm in slices[0] and firm in slices[1]:
            assert B[4].get(firm,0)-A[4].get(firm,0)==B[1].get(firm,0),(firm,'daily does not match cumulative delta')
        trans='_to_'.join(cell);site['transition']=trans;sites.append(site)
        for ix,center,recipe,declared,present,active,n,posts,reason,outputs,limits in gdata:
            if not present: continue
            for dim,key in [('all','all'),('recipe',recipe),('center',center),('stop_reason',reason or 'produced')]:
                sink=groups[(ix,dim,key or '(not recorded)',trans)]
                sink['plants']+=1;sink['on_shift']+=active
                if active:
                    sink['batches']+=n;sink['actual_posts']+=posts
            if declared is not None:
                for good in set(declared):
                    rr=goods[(ix,good,trans)];rr['registered_producers']+=1;rr['active_registered_producers']+=active
            for good,num in outputs.items():
                rr=goods[(ix,good,trans)];rr['producers_actually_posting']+=1;rr['actual_milli']+=num
    out=args.outdir;out.mkdir(exist_ok=True,parents=True)
    save(out/'plants.csv',list(sites[0]),sites)
    save(out/'groups.csv',['day_index','dimension','key','transition','plants','on_shift','batches','actual_posts'],
        (dict(day_index=d,dimension=e,key=k,transition=c,**v) for (d,e,k,c),v in sorted(groups.items())))
    save(out/'goods.csv',['day_index','good','transition','registered_producers','active_registered_producers','producers_actually_posting','actual_milli'],
        (dict(day_index=i,good=g,transition=t,**v) for (i,g,t),v in sorted(goods.items())))
    checks['transitions']=dict(sorted(Counter(q['transition'] for q in sites).items()))
    checks['scope']='Same SKU addition only. Actual posts are last observed staffing restricted to a currently completed shift; ancillary shifts excluded. Multiple output SKUs are not mutually exclusive producer buckets. Blank=unobserved, not zero.'
    checks['sources']=[p.name for p in [args.first,args.second,args.roster,args.outputs] if p]
    (out/'summary.json').write_text(json.dumps(checks,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(j(checks))
if __name__=='__main__': main()
