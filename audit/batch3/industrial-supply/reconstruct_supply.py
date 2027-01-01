"""Reconcile archived full-world rows with independent producer events and funded checkout.
Inputs are unchanged Phase/Rounds 4–6 observations; no new simulation, price or quantity fitting.
Usage: python reconstruct_supply.py ROUND4_RUNTIME TARGET_DIR
"""
from pathlib import Path
import csv, sys, json, hashlib, statistics, math
from collections import defaultdict, Counter
root,out=map(Path,sys.argv[1:3]);out.mkdir(parents=True,exist_ok=True)
goods=('kerosene','industrial_chemicals','pig_iron','steel','machinery','railway_equipment')
balance_goods=(*goods,'crude_petroleum','electricity_service')
source={}
def watch(rel):
    p=root/rel
    if rel not in source:
        with p.open('rb') as f: source[rel]=hashlib.file_digest(f,'sha256').hexdigest()
    return p
def j(rel):
    with watch(rel).open() as f: return json.load(f)
def rows(rel):
    with watch(rel).open() as f: yield from csv.DictReader(f)
def file(name,cols,data):
    with (out/name).open('w',newline='') as f:
        w=csv.writer(f,lineterminator="\n");w.writerow(cols);w.writerows(data)
by={(int(r['day']),r['commodity']):r for r in rows('r5combined/by_good.csv')}
ships=defaultdict(Counter)
for r in rows('evidence-r5/r5-shipments-by-flow.csv'):
    k=int(r['day']),r['good']
    # Previous observer used latest-arrival deltas. Do not treat difference as in-transit without independent confirmation.
    ships[k]['gross_dispatched_or_latest']+=float(r['in_transit_plus_latest_arrival'])
centers=j('opening-r5/09_carried_orders.json')['local']
opening_country={k:n['unit'] for k,n in centers.items()}
pop0=sum(n['residents'] for n in centers.values())
trace=[];classes=[];factory=[];nation=[]; physical=[]; last_stock={}; cargo=[]; receipts=[]
for day in range(8):
    rr=j(f'r5combined/day{day}.json')
    if day:
        snapshot=j(f'evidence-r5/d{day}-decoded.json')
        native=snapshot['local_markets']
        for shipment in snapshot.get('last_arrivals',[]):
            if shipment['commodity']=='kerosene':
                cargo.append([day,shipment['origin'],shipment['destination'],shipment['units'],shipment['origin']!=shipment['destination']])
        for item in snapshot['ledger']['transactions'].get('1',[]):
            if not isinstance(item,list) or item[0]!='map':continue
            t=dict(item[1]); minute=int(t['effective_minute'][1]); identifier=t['transaction_id']
            if (day-1)*1440 < minute <= day*1440 and t['kind']=='purchase' and ':kerosene:' in identifier:
                receipts.append([day,minute,identifier,int(t['amount'][1])])

        allc=Counter(); funded=Counter()
        for c,node in native.items():
            ck=node.get('class_checkout',{}).get('kerosene')
            fd=node.get('funded_household',{}).get('kerosene')
            if ck:
                for tier,(asked,bought) in enumerate(ck['amounts']):
                    allc[tier,'asked']+=asked;allc[tier,'bought']+=bought
            if fd:
                funded['filled']+=fd[0];funded['pending']+=fd[1]
        for k in range(5):
            classes.append([day,('manual','smallholder','salaried','proprietor','unclassified')[k],allc[k,'asked'],allc[k,'bought'],allc[k,'asked']-allc[k,'bought']])
    for good in balance_goods:
        gg={u:x[good] for u,x in rr['macro'].items()}
        summed={k:sum(x[k] for x in gg.values()) for k in ('inventory','produced','imports','exports','demanded','consumed','unmet')}
        ss=by.get((day,good),{})
        if day:
            assert math.isclose(summed['produced'],sum(float(ss[k]) for k in ('formal','workshop','resource','direct')),abs_tol=1e-5)
        if day:
            debit=lambda key:sum(float(n.get(key,{}).get(good,0)) for n in native.values())
            off=debit('off_market_output'); materials=debit('material_turnover')
            losses=sum(n.get('warehouse',{}).get('last_day',{}).get('lost_units',{}).get(good,0) for n in native.values())
            # Warehouse reports can include off-shelf stock. This identity is diagnostic,
            # not an assumption that every loss occurred on a hub shelf. Only close where proven.
            # The first paid_orders bucket is actual spot purchases since the last roll,
            # not the decayed next-shift forecast. May overlap other columns outside kerosene:
            # retain the diagnostic residual for those commodities rather than force closure.
            other_spot=sum(n.get('paid_orders',{}).get(good,[0,0])[0] for n in native.values())
            residual=last_stock[good]+summed['produced']-off+summed['imports']-summed['exports']-summed['consumed']-materials-losses-other_spot-summed['inventory']
            physical.append([day,good,last_stock[good],summed['produced'],off,summed['imports'],summed['exports'],summed['consumed'],materials,losses,other_spot,summed['inventory'],residual])
        last_stock[good]=summed['inventory']
        if day and good=='kerosene':
            assert abs(residual)<1e-6, (day,good,residual)
            # Never reconstruct absent WWOB checkout/market fields as an observed zero.
            # Reconciliation to the FULL 151-market stock vector is required on every day.
            assert math.isclose(sum(allc[k,'bought'] for k in range(5)),summed['consumed'],abs_tol=1e-5)
            assert math.isclose(sum(allc[k,'asked'] for k in range(5)),summed['demanded'],abs_tol=1e-5)
            assert math.isclose(funded['filled'],summed['consumed'],abs_tol=1e-5)
            assert math.isclose(funded['pending'],summed['unmet'],abs_tol=1e-5)
        closed=sum(x['inventory']<0.001 for x in gg.values())
        trace.append([day,good,*(summed[k] for k in ('inventory','produced','imports','exports','demanded','consumed','unmet')),
             *(float(ss.get(k,0)) for k in ('formal','workshop','resource','direct')),
             sum(x['unmet']>0.001 for x in gg.values()),closed,statistics.median(x['price_centimes'] for x in gg.values()),
             ships[day,good]['gross_dispatched_or_latest']])
        for u,x in gg.items():nation.append([day,u,good,*(x[k] for k in ('inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes'))])
    for r in rr['rows']:
        if r['recipe']!='oil_refinery':continue
        stop=r['stop'] or {};q=stop.get('assessment',{})
        factory.append([day,r['polity'],r['site'],r['last_batches'],r['cum_batches'],r['input_balance_milli']['crude_petroleum']/1000,
           r['input_balance_milli']['coal']/1000,r['last_batches']*r['installed_outputs']['kerosene']/1000,
           r['cash'],stop.get('reason',''),q.get('center',''),q.get('crew',''),q.get('labor_batches',''),q.get('commissioned_batches',''),
           q.get('available_cash',''),q.get('replacement_margin',''),json.dumps(q.get('missing_materials',[]))])
file('world_daily.csv',['day','good','public_stock','gross_produced','imports_received','exports_dispatched','demanded','consumed','unmet','formal','workshop','resource','direct','markets_unmet','markets_shelf_below_one_milli','median_polity_quote_centimes','shipment_plus_latest_arrival_not_stock'],trace)
file('polity_daily.csv',['day','polity','good','inventory','produced','imports','exports','demanded','consumed','unmet','price_centimes'],nation)
file('shelf_flow_diagnostic.csv',['day','good','previous_shelf','gross_output','off_market_output','imports','exports','household_consumed','actual_material_turnover','reported_storage_loss_including_non_shelf','nonhousehold_spot_after_roll','closing_shelf','residual_not_assumed_loss'],physical)
file('kerosene_arrivals.csv',['day','origin','destination','tonnes','cross_border'],cargo)
file('kerosene_nonhousehold_receipts.csv',['day','minute','transaction_id','posted_centimes'],receipts)
assert math.isclose(sum(r[3] for r in cargo),sum(row[5] for row in physical if row[1]=='kerosene'),abs_tol=1e-6)
file('kerosene_class_checkout.csv',['day','household_class','requested_t','obtained_t','unfilled_t'],classes)
file('refinery_days.csv',['day','polity','site','last_batches','cumulative_batches','prepaid_crude_remaining_t','prepaid_coal_remaining_t','kerosene_output_t','site_operating_cash_centimes','stop_reason','assessed_center','crew','labor_batches','commissioned_batches','local_available_cash_centimes','replacement_margin_centimes','missing_materials'],factory)
stages=defaultdict(Counter)
for r in rows('opening-r5/opening-market-stage.csv'):
    if r['good'] not in balance_goods:continue
    for field in ('public_aggregate','center_sum','factory_balance','registered_initial_material_plan'):
        if r[field]!='':stages[r['stage'],r['good']][field]+=float(r[field])
file('opening_stock_stages.csv',['stage','good','public_stock','sum_local_shelves_if_applicable','factory_balance','plant_material_plan'],
     ([*k,*(z.get(f,'') for f in ('public_aggregate','center_sum','factory_balance','registered_initial_material_plan'))] for k,z in sorted(stages.items())))
abcols=['day','good']+[f'{metric}_{v}' for metric in ('inventory','produced','demanded','consumed','unmet','imports','exports') for v in ('baseline','candidate','delta')]
file('baseline_vs_AB_pressure_ONLY.csv',abcols,([r[k] for k in abcols] for r in rows('evidence-r6/comparison_world_goods.csv') if r['good'] in goods))
# Aggregate raw observation of every relevant anonymous process, including materials, wages, hours.
froms=defaultdict(Counter)
with watch('r5combined/events.jsonl').open() as f:
    for line in f:
        a=json.loads(line)
        if a['k']!='batch' or a['r'] not in ('oil_refinery','chemical_works','blast_furnace','steelworks','machine_works','railway_works'):continue
        q=froms[int(a['day']),a['u'],a['c'],a['r']];q['batches']+=a['b'];q['labor_hours']+=a['h'];q['assessed_payroll_centimes']+=a['gross_payroll']
        for g,n,*_ in a['i']:q['input:'+g]+=n
        for g,n,*_ in a['o']:q['output:'+g]+=n
file('anonymous_source_uses.csv',['day','polity','center','recipe','metric','quantity'],([*k,metric,n] for k,q in sorted(froms.items()) for metric,n in sorted(q.items())))
file('source_sha256.csv',['relative_path','sha256'],sorted(source.items()))
print(f'opening residents {pop0:.0f}; 8 snapshots; {len(centers)} centers; {len(nation)} polity-good-days; 7 x 5 class balances passed')
