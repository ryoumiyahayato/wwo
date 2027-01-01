"""Normalize the observer sidecar, and explain zero commissions using dispatch-time (not end-of-day) quotes."""
from pathlib import Path
import argparse,json,csv
from collections import defaultdict,Counter
def jd(obj): return json.dumps(obj,sort_keys=True,ensure_ascii=False,separators=(',',':'))
def dump(p,rows,fields):
    with p.open('w',newline='',encoding='utf-8') as f:
        w=csv.DictWriter(f,fields);w.writeheader();w.writerows(rows)
def main():
    p=argparse.ArgumentParser()
    p.add_argument('evidence',type=Path);p.add_argument('stderr',type=Path);p.add_argument('out',type=Path)
    p.add_argument('--last',type=int,default=2)
    a=p.parse_args();a.out.mkdir(parents=True,exist_ok=True)
    known={}; scopes={}; per=defaultdict(dict); lines=[]; drows=[]; tr_source={}
    for day in range(1,a.last+1):
        sample=json.loads((a.evidence/f'd{day}.json').read_text())
        assert day==sample['day'] and sample['minute']==day*1440
        assert sample['cash_difference_centimes']==sample['credit_difference_centimes']==0
        for x in sample['plants']:
            firm=x['firm']; k=(day,firm); assert k not in known
            known[k]=x; scopes.setdefault(day,[]).append(firm)
    with a.stderr.open() as f:
        for s in f:
            s=s.strip()
            if not s.startswith(('CYCLE_DEMAND ','CYCLE_OUTPUT ')):continue
            k,t=s.split(' ',1);z=json.loads(t);day,r=divmod(z['minute'],1440)
            if day>a.last:continue
            assert not r and (day,z['firm']) in known
            plant=known[day,z['firm']];g=z['good']
            if k=='CYCLE_OUTPUT':
                assert z['quantity_milli']>0 and plant['actual_daily_batches']==z['batches']>0
                key=(day,z['firm'])
                assert g not in per[key], (key,g,'duplicate plant SKU posting')
                per[key][g]=z['quantity_milli']
                assert z['actual_posts']==plant['last_staffed']
                lines.append(dict(day=day,firm=z['firm'],good=g,milli=z['quantity_milli']))
                labor={x:z[x] for x in ['actual_posts','plant_hours','named_hours','supplier_hours','supplier_wages','unpaid_payroll']}
                assert tr_source.setdefault(key,labor)==labor, 'cannot add labor on different joint products twice'
            else:
                if (plant.get('stop') or {}).get('reason')!='NoFundedDemand':continue
                gross=z['turnover']+z['open']+z['pending_assets']; qty=z['shortfall']
                if g=='electricity_service' or 'namdang' in z['firm']:
                    cause='dedicated_circuit_or_field'
                elif qty>0:
                    if qty*1000<max(1,z['lot_milli']*.025):cause='below_indivisible_lot_threshold'
                    else:cause='facility_specific_order_gate'
                elif gross==0:cause='no_visible_funded_order'
                elif z['committed']==0 and z['shelf']>0:cause='physical_shelf_covers_net_order'
                elif z['committed']>0 and gross>z['shelf']:cause='prior_output_needed_for_coverage'
                elif z['committed']>0:cause='shelf_and_prior_output_not_separable'
                else:cause='incomplete_source'
                drows.append(dict(day=day,recipe=plant['recipe'],reason=plant['stop']['reason'],
                    cause=cause,gross=gross,**z))
    for (d,i),plant in known.items():
        assert (plant['actual_daily_batches']>0)==((d,i) in tr_source), (d,i,'missing physical output')
    with (a.out/'roster.jsonl').open('w') as f:
        for (d,i),x in known.items():
            print(jd(dict(day=d,firm=i,center=x['center'],recipe=x['recipe'],goods=sorted(x['output_bill_milli']))),file=f)
    with (a.out/'output.jsonl').open('w') as f:
        for x in lines:print(jd(x),file=f)
    dump(a.out/'funded-demand-at-dispatch.csv',drows,['day','firm','center','recipe','reason','good','cause','lot_milli','gross','turnover','open','pending_assets','shelf','committed','shortfall','minute'])
    dump(a.out/'producing-labor.csv',[dict(day=d,firm=i,**j) for (d,i),j in tr_source.items()],
        ['day','firm','actual_posts','plant_hours','named_hours','supplier_hours','supplier_wages','unpaid_payroll'])
    reasons=defaultdict(set)
    for z in drows:reasons[z['day'],z['firm']].add(z['cause'])
    for (d,i),x in known.items():
        if (x.get('stop') or {}).get('reason')=='NoFundedDemand':
            assert (d,i) in reasons,(d,i,'missing no-commission dispatch quote')
    aggregates=defaultdict(Counter)
    for (d,i),causes in reasons.items():
        prev=known.get((d-1,i));prefix=('no_prev' if not prev else 'from_on' if prev['actual_daily_batches'] else 'from_off')
        aggregates[d,prefix]['+'.join(sorted(causes))]+=1
    dump(a.out/'funded-demand-by-cause.csv',[
        dict(day=d,previous=prev,combination=causes,distinct_plants=n)
        for (d,prev),counts in sorted(aggregates.items()) for causes,n in counts.most_common()],
        ['day','previous','combination','distinct_plants'])
if __name__=='__main__':main()
