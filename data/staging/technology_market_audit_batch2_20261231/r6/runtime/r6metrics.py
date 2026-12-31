import csv,collections,json,sys,hashlib
from pathlib import Path
root=Path(__file__).resolve().parent
e=root/'evidence-r6'; r4=e
D=int(sys.argv[1]);uk='british_isles_1900'
def j(p):return json.load(open(p))
def snap(d):return j(e/f'day{d}.json')
def events(d):
 p=e/'events.jsonl'
 for l in open(p):
  try:r=json.loads(l)
  except json.JSONDecodeError:continue
  try:day=int(r.get('day',-1))
  except (ValueError,TypeError):continue
  if day==d:yield r
def write(name,h,rows):
 with open(e/name,'w') as f:
  w=csv.writer(f);w.writerow(h);w.writerows(rows)
snapshots={d:snap(d) for d in range(D+1)}; goods=[];work=[]; coal=[];coalinputs=[]; ledger=[];firms=[]; labor_actual=[]; events_all=[]; ship_rows=[]; 
prev_due={};
for d,v in snapshots.items():
 for u,gs in v['macro'].items():
  for g,x in gs.items():goods.append([d,u,g,*[x[k] for k in ('inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes')]])
 for x in v['rows']:
  firms.append([d,x['polity'],x['site'],x['recipe'],x['last_batches'],x['cash'],x['stop'].get('reason') if x['stop'] else ''])
 if d==0:continue
 z=j(e/f'd{d}-decoded.json')
 ship=collections.Counter();arrive=collections.Counter()
 for q in v['shipments_and_latest_arrivals']:ship[q['origin'],q['destination'],q['good']]+=q['units']
 for q in z.get('last_arrivals',[]):arrive[q['origin'],q['destination'],q['commodity']]+=q['units']
 for o,dest,g in sorted(ship.keys()|arrive.keys()):
  ship_rows.append([d,o,dest,g,ship[o,dest,g],arrive[o,dest,g],ship[o,dest,g]-arrive[o,dest,g]])
 ukcenters=set(); m=collections.defaultdict(collections.Counter); ci=collections.Counter()
 for a in events(d):
  u=a['u'];k=a['k'];c=a['c']
  if u==uk:ukcenters.add(c)
  if k=='batch':
   m[u]['hours_'+a['src']]+=a['h'];m[u]['gross_assessed_'+a['src']]+=a['gross_payroll']
   if u==uk:
    for g,q,*b in a['i']:
     if g=='coal':ci[a['r'] or 'generic',b[-1]]+=q
  elif k=='named':m[u]['hours_formal']+=a['h'];m[u]['gross_assessed_formal']+=a['gross_payroll']
  elif k=='fund':m[u]['gross_distributable']+=a['gross_available'];m[u]['withholding']+=a['withholding']
 for u,r in sorted(m.items()):work.append([d,u,*[r[k] for k in ['hours_workshop','hours_resource','hours_formal','gross_assessed_workshop','gross_assessed_resource','gross_assessed_formal','gross_distributable','withholding']]])
 for (recipe,kind),units in sorted(ci.items()):coalinputs.append([d,recipe,kind,units])
 x=v['macro'][uk]['coal']; prev=snapshots[d-1]['macro'][uk]['coal']
 local=z['local_markets']; off=sum(local.get(c,{}).get('off_market_output',{}).get('coal',0) for c in ukcenters)
 materials=sum(local.get(c,{}).get('material_turnover',{}).get('coal',0) for c in ukcenters)
 anon=sum(ci.values());origin=sum(y.get('coal',{}).get('units',0) for c in ukcenters for y in local.get(c,{}).get('short_legs',{}).get('origin',{}).values()); 
 due={(c,int(day)):q.get('coal',0) for c in ukcenters for day,q in local.get(c,{}).get('short_legs',{}).get('arrivals',{}).items() if q.get('coal',0)>0}; delivered=sum(max(0,q-due.get(key,0)) for key,q in prev_due.items() if key[1]<=d); prev_due=due
 closure=prev['inventory']+x['produced']-off+x['imports']-x['exports']+delivered-x['consumed']-materials-x['inventory']
 coal.append([d,prev['inventory'],x['produced'],off,x['imports'],x['exports'],x['consumed'],anon,materials-anon,materials,x['inventory'],origin,sum(due.values()),delivered,closure])
 r=z['ledger'];groups=collections.Counter();groupn=collections.Counter()
 txs=r['transactions'].get('1',[])
 for t in txs:
  if not isinstance(t,list) or t[0]!='map':continue
  x=dict(t[1]); minute=int(x['effective_minute'][1])
  if not (d-1)*1440<minute<=d*1440:continue
  prefix=x['transaction_id'].split(':')[0];k=x['kind'];q=int(x['amount'][1]);groups[k,prefix]+=q;groupn[k,prefix]+=1
 for (k,pre),q in sorted(groups.items()):ledger.append([d,k,pre,q,groupn[k,pre]])
 staff=z.get('enterprises',{}).get('industry_staffed_positions',{})
 # Positions at saved delta only; do not assume unchanged missing values are zero.
 labor_actual.append([d,len(staff),sum(x for x in staff.values() if isinstance(x,int)),len(r.get('factory_budgets',{}))])
write('r6-market-all.csv',['day','polity','good','inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes'],goods)
write('r6-work-funds.csv',['day','polity','workshop_hours','resource_hours','formal_hours','workshop_gross_assessed','resource_gross_assessed','formal_gross_assessed','gross_distributable','withholding'],work)
write('r6-uk-coal.csv',['day','opening_public','gross_produced','off_market_output','imports','exports','household_consumed','anonymous_input','named_net_market_material','material_turnover','closing_public','origin_stock_snapshot','short_leg_transit_stock','short_leg_due_queue_retired','unexplained_public_residual'],coal)
write('r6-uk-coal-by-recipe.csv',['day','recipe','input_kind','units'],coalinputs)
write('r6-ledger-posted.csv',['day','kind','transaction_id_prefix','posted_centimes','transaction_count'],ledger)
write('r6-formal-site-days.csv',['day','polity','site','recipe','actual_batches','available_cash','stop_reason'],firms)
write('r6-recorded-staff-delta.csv',['day','firm_records_in_native_delta','positions_sum_in_delta_NOT_world_total','factory_budget_record_count'],labor_actual)

write("r6-shipments-by-flow.csv",["day","origin","destination","good","in_transit_plus_latest_arrival","latest_arrivals_gross","derived_in_transit"],ship_rows)
