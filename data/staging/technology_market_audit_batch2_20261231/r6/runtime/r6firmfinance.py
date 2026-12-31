import json,csv,collections
from pathlib import Path
root=Path(__file__).resolve().parent
out=root/'evidence-r6';data=[]
for variant,dir in [('baseline',root/'evidence-r5'),('candidate',out)]:
 for day in range(1,8):
  obs=(root/'r5combined' if variant=='baseline' else out)/f'day{day}.json'
  rows=json.load(open(obs))['rows']
  d=json.load(open(dir/f'd{day}-decoded.json'))
  a={f'account:{x["site"].removeprefix("site:")}':x for x in rows}
  # Verify keys against actual delta account IDs and transaction endpoints. This is a
  # direct account cash flow view, not an allocation to every site of a shared operator.
  known=set(d['ledger'].get('accounts',{}));c=collections.Counter();n=collections.Counter()
  for t in d['ledger']['transactions'].get('1',[]):
   if not (isinstance(t,list) and t[0]=='map'):continue
   x=dict(t[1]);m=int(x['effective_minute'][1]);q=int(x['amount'][1])
   if not (day-1)*1440<m<=day*1440:continue
   for field,way in [('from_account_id','out'),('to_account_id','in')]:
    acct=x[field]
    if acct in a:
     known.add(acct); c[acct,way,x['kind']]+=q;n[acct,way,x['kind']]+=1
  for (acct,way,kind),q in sorted(c.items()):
   x=a[acct];data.append([variant,day,acct,x['site'],x['recipe'],x['polity'],way,kind,q,n[acct,way,kind],x['cash']])
with open(out/'comparison_firm_posted_cash.csv','w') as f:
 w=csv.writer(f);w.writerow(['variant','day','matched_site_account','site','recipe','polity','direction','ledger_kind','actual_posted_centimes','posted_transaction_count','observed_site_operating_account_cash']);w.writerows(data)
