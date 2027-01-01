"""Read archived, explicit industrial observer runs; never starts a game or supplies capital.
Usage: python compare_joint.py --baseline DIR --candidate DIR --mode joint --days 1 \
  --baseline-log baseline.stderr --candidate-log joint.stderr --out comparison.json
The specimen is data attached to a real run, not a substitute for running it.
"""
import argparse, json, math, re, sys, hashlib
from collections import Counter
from pathlib import Path
parser=argparse.ArgumentParser(description=__doc__)
for k in ('baseline','candidate','baseline-log','candidate-log','out'):
    parser.add_argument('--'+k,required=True,type=Path)
parser.add_argument('--refinery-test-log',type=Path,help='Optional separate native directed retrofit log; printed quantities and final test summary required')
parser.add_argument('--mode',choices=['paris','equipment','joint'],required=True)
parser.add_argument('--opening-revision',choices=[1,2],type=int,default=2,
    help='Default corrected stock estimates (V2) for equipment/joint. V1 is an archived diagnostic, not a passing historical supply candidate.')
parser.add_argument('--days',type=int,choices=range(1,8),required=True)
a=parser.parse_args()
E=('machinery','railway_equipment'); PAR='market:center:place:paris'; CLICHY='site:paris_clichy_1890'
if a.baseline_log.resolve()==a.candidate_log.resolve():parser.error('mode-specific stderr files must be separate')
def sha(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def load(p):return json.loads(p.read_text())
def approx(x,y):return math.isclose(x,y,rel_tol=1e-10,abs_tol=1e-6)
checks=[]; hashes={}
def add(check,status,detail):checks.append(dict(check=check,status=status,evidence=detail))
def verify(k,b,v):add(k,'PASS' if b else 'FAIL',v)
def optional(k,obs,detail):add(k,'OBSERVED' if obs else 'UNVERIFIED',detail)
def flows(p,m):
    if not p.is_file():add(m+'/native_flows','UNVERIFIED','stderr absent');return []
    hashes[str(p)]=sha(p)
    t=p.read_text(errors='strict'); ret=[]
    for l in t.splitlines():
        if l.startswith('B3FLOW '):
            r=json.loads(l[7:])
            if 0<int(r['minute'])<=a.days*1440:ret.append(r)
    # Compare day stamps only for this mode; do not mix modes or a partial last day.
    stamps=[int(d) for key,d in re.findall(r'CHECKPOINT mode=(\w+) day=(\d+)',t) if key==m]
    verify(m+'/checkpoints',set(range(a.days+1))<=set(stamps),stamps)
    unexpected=[key for key in re.findall(r'CHECKPOINT mode=(\w+) day=',t) if key!=m]
    verify(m+'/one_run_per_log',not unexpected,unexpected[:4])
    return ret
def read(d,m):
    arr=[]
    for day in range(a.days+1):
        p=d/f'{m}-d{day}.json'; hashes[str(p)]=sha(p); v=load(p)
        if v['day']!=day:raise ValueError(f'{p}:wrong day')
        arr.append(v)
    restore=d/f'{m}-d{a.days}-restored.json'
    if restore.is_file():
        hashes[str(restore)]=sha(restore);verify(m+'/restore_same_aggregate',arr[-1]==load(restore),restore.name)
    else:add(m+'/restore_same_aggregate','UNVERIFIED','No certified restored snapshot at requested final day')
    # The serialized production version is snake_case. Do not accept inferred labels.
    b={'baseline':'batch_x','paris':'paris_clichy1900_v1','equipment':f'equipment_works1900_v{a.opening_revision}','joint':f'paris_clichy_equipment1900_v{a.opening_revision}'}
    verify(m+'/opening',all(v['basis']==b[m] for v in arr),[v['basis'] for v in arr])
    verify(m+'/conservation',all(v['cash_difference_centimes']==v['credit_difference_centimes']==0 for v in arr),
           [[v['cash_difference_centimes'],v['credit_difference_centimes']] for v in arr]);return arr
def check_equipment(vv,ev,m,gate):
    balances={};opening_credit={}; usable=Counter();anonymous_prev=Counter(); proof=Counter()
    for day,v in enumerate(vv):
        firms=v['firms']; book=v.get('equipment_markets')
        if book is None:
            add(m+'/anonymity','UNVERIFIED','No global physical production check, named firms alone do not prove zero anonymous production');return {}
        unique={(r['polity'],r['good']) for r in book}
        if len(book)!=len(unique) or len({r['polity'] for r in book})==0 or set(r['good'] for r in book)!=set(E) or len(unique)!=2*len({r['polity'] for r in book}):
            raise ValueError('incomplete or duplicated equipment-good manifest')
        if day==0:
            opening_credit={(r['site'],g):int(q) for r in [*firms,*v.get('equipment_input_owners',[])] for g,q in r['reserve_milli'].items() if g in E}
        for g in E:
            official=sum(r['daily_batches']*r['output_bill_milli'].get(g,0)/1000 for r in firms)
            actual=sum(float(r['produced']) for r in book if r['good']==g)
            remainder=actual-official
            if not approx(remainder,0):anonymous_prev[g]+=remainder
            balances[str(day)+'/'+g]=dict(produced=actual,registered=official,other=remainder,
                end_shelf=sum(r['inventory'] for r in book if r['good']==g),
                market_receipts=sum(r['imports'] for r in book if r['good']==g))
            if day and gate:verify(f'{m}/d{day}/{g}/no_other_output',approx(actual,official),[actual,official,remainder])
            proof[g]+=official
        arrivals=v.get('latest_equipment_arrivals')
        if arrivals is not None and day:
            receipts={g:0. for g in E}
            for lot in arrivals:
                if lot['good'] not in E:raise ValueError('unexpected good in equipment arrival')
                receipts[lot['good']]+=float(lot['units'])
            for g in E:
                recorded=balances[str(day)+'/'+g]['market_receipts']
                # The engine retains a latest arrival view; it is not necessarily today's
                # receipt list. Never force equality or sum this view across days.
                add(f'{m}/d{day}/{g}/arrival_view','MEASURED',
                    dict(market_receipts=recorded,latest_arrival_view=receipts[g],not_a_production_entry=True))
    for r in ev:
        if r.get('event')!='actual_input_withdrawal' or r['good'] not in E:continue
        k=(r['site'],r['good'])
        if r['used_milli']<=0:continue
        verify(m+'/actual_equipment_bill/'+r['site']+'/'+r['good'],
               all(r[n]>=0 for n in ('from_prepaid_reserve_milli','direct_milli','from_local_shelf_milli')) and r['used_milli']==sum(r[n] for n in ('from_prepaid_reserve_milli','direct_milli','from_local_shelf_milli')),r)
        if r['from_prepaid_reserve_milli']>0 and r['minute']<=1440 and opening_credit.get(k,0)>=r['from_prepaid_reserve_milli']:
            usable[r['good']]+=r['from_prepaid_reserve_milli']
        if r['from_local_shelf_milli']>0:proof['shelf_used/'+r['good']]+=r['from_local_shelf_milli']
    if gate:
        for g in E: optional(m+'/'+g+'/formal_operates',proof[g]>0,proof[g])
        # The observer does not enumerate every end user's opening reserve. Only label a
        # pre-existing use if both that site's opening stock and its matching withdrawal exist.
        for g in E: optional(m+'/'+g+'/verified_opening_reserve_used',usable[g]>0,dict(milli=usable[g],shelf_use_milli=proof['shelf_used/'+g]))
    return balances
def real_industry(vv, ev, m, paris):
    metered=sum(1 for r in ev if r.get('event')=='actual_input_withdrawal')
    optional(m+'/per_site_actual_source_flows',metered>0,metered)
    for day,v in enumerate(vv):
        g=v['refinery_gate_controls']
        verify(m+f'/d{day}/research_eligibility_only',g['now_all_knowledge_base'] and not g['now_all_knowledge_cracking']
               and not g['later_only_distillation_cracking'] and g['later_all_knowledge_cracking'],g)
        powers=v['france_local_power']
        if day and paris:
            power_by_center={r['center']:float(r['produced']) for r in powers}
            named=Counter()
            for plant in v['firms']:
                if plant.get('center') in power_by_center:
                    named[plant['center']]+=plant['daily_batches']*plant['output_bill_milli'].get('electricity_service',0)/1000
            if sum(power_by_center.values())>1e-9:
                verify(m+f'/d{day}/generation_only_at_registered_generating_centers',
                    all(approx(generated,named[c]) for c,generated in power_by_center.items()),
                    {c:[generated,named[c]] for c,generated in power_by_center.items() if generated or named[c]})
            else:add(m+f'/d{day}/generation_only_at_registered_generating_centers','UNVERIFIED',
                'No French center produced; zero everywhere cannot validate network separation')
            eligible_draw=[r for r in ev if (day-1)*1440<int(r['minute'])<=day*1440 and
                r.get('event')=='actual_input_withdrawal' and r.get('good')=='electricity_service' and r['used_milli']>0 and r['center']==PAR]
            if eligible_draw:
                verify(m+f'/d{day}/paris_site_physically_drew_electricity',sum(r['used_milli'] for r in eligible_draw)<=1000*power_by_center[PAR]+1e-5,
                    [{k:r.get(k) for k in ('site','center','minute','used_milli','source_grid')} for r in eligible_draw])
            else:add(m+f'/d{day}/paris_site_physically_drew_electricity','UNVERIFIED','No observed named industrial withdrawal; household or business delivery cannot be presumed.')
        if any(r['center']==PAR and r['produced']>1e-9 for r in powers):
            optional(m+f'/d{day}/paris_actual_local_generation',True,[r for r in powers if r['center']==PAR])
        if paris:
            site=[r for r in v['firms'] if r['site']==CLICHY]
            verify(m+f'/d{day}/correct_installed_power',len(site)==1 and site[0]['center']==PAR and site[0]['installed'],[r.get('method') for r in site])
        verify(m+f'/d{day}/no_carried_electric_stock',all(approx(r['inventory'],0) for r in powers),
               max((abs(r['inventory']) for r in powers),default=None))
        refinery=[r for r in v['firms'] if r['recipe']=='oil_refinery']
        verify(m+f'/d{day}/no_1900_cracking',bool(refinery) and all(r['method']!='oil_refinery.cracking' for r in refinery),
               [[r['site'],r['method'],r['daily_batches']] for r in refinery])
        # Collection is not receipt: emitted named batches verify only their own inputs/outputs.
        if not day:continue
        fe=[r for r in ev if (day-1)*1440<int(r['minute'])<=day*1440]
        for site in [*refinery,*([r for r in v['firms'] if r['site']==CLICHY] if paris else [])]:
            if site['daily_batches']<=0:continue
            s=site['site'];q=site['daily_batches']
            inputs=Counter();outputs=Counter()
            for r in fe:
                if r['site']!=s:continue
                if r['event']=='actual_input_withdrawal':
                    inputs[r['good']]+=r['used_milli']
                    verify(f'{m}/d{day}/{s}/{r["good"]}/debit_sources',
                           all(r[n]>=0 for n in ('from_prepaid_reserve_milli','direct_milli','from_local_shelf_milli')) and r['used_milli']==r['from_prepaid_reserve_milli']+r['direct_milli']+r['from_local_shelf_milli'],r)
                elif r['event']=='actual_output':outputs[r['good']]+=r['milli']
            if inputs and outputs:
                expected_in={k:q*n for k,n in site['input_bill_milli'].items() if n};expected_out={k:q*n for k,n in site['output_bill_milli'].items() if n}
                verify(f'{m}/d{day}/{s}/bill_matches_physical_posting',dict(inputs)==expected_in and dict(outputs)==expected_out,
                       dict(inputs=dict(inputs),output=dict(outputs),batches=q))
            else:add(f'{m}/d{day}/{s}/bill_matches_physical_posting','UNVERIFIED',{'batches':q,'observed_inputs':dict(inputs),'observed_outputs':dict(outputs)})
    load=sum(r['used_milli'] for r in ev if r.get('event')=='actual_input_withdrawal' and r.get('good')=='electricity_service' and r.get('center')==PAR)
    gen=sum(r['milli'] for r in ev if r.get('event')=='actual_output' and r.get('good')=='electricity_service' and r.get('site')==CLICHY)
    if paris:optional(m+'/paris_plant_actually_generated',gen>0,dict(generated_milli_MWh=gen,reported_local_industrial_draw_milli_MWh=load))
    add(m+'/clichy_named_subscriber_or_street_exclusion','UNVERIFIED','The model exposes a market center, not a feeder/meter receipt. A running generator does not prove any named street was supplied.')
    add(m+'/1913_actual_retrofit_invoice','UNVERIFIED','Eligibility controls are not a 1913 payment or commissioned retrofit; this observer is limited to the opening.')
baseline=read(a.baseline,'baseline'); cand=read(a.candidate,a.mode)
oldflow=flows(a.baseline_log,'baseline');newflow=flows(a.candidate_log,a.mode)
old=check_equipment(baseline,oldflow,'baseline',False); new=check_equipment(cand,newflow,a.mode,a.mode in ('equipment','joint'))
if old and new:
    if a.mode in ('equipment','joint'):
        for g in E:
            x=old['0/'+g]['end_shelf'];y=new['0/'+g]['end_shelf']
            if a.opening_revision==1:
                add('archived_v1/'+g+'/opening_inventory','DIAGNOSTIC',
                    dict(baseline=x,archived=y,delta=y-x,qualification='known stock-link regression; no historical validation'))
            elif a.mode=='equipment':
                verify('pair/d0/'+g+'/same_estimated_stock',approx(x,y),dict(baseline=x,candidate=y))
            else:
                # A separate site may protect its own genuine material
                # subscription. Never silently treat a changed opening as
                # equal without separately reading those subscriptions.
                add('joint/d0/'+g+'/opening_estimate_compare','MEASURED',
                    dict(baseline=x,candidate=y,delta=y-x,check_subscriptions_independently=True))
    for day in range(a.days+1):
        p0={r['polity'] for r in baseline[day]['equipment_markets']};p1={r['polity'] for r in cand[day]['equipment_markets']}
        verify(f'pair/d{day}/same_market_coverage',p0==p1,dict(old=len(p0),new=len(p1)))
    for g in E:
        positive=sum(old[str(day)+'/'+g]['other'] for day in range(a.days+1))
        optional('baseline/anonymous_positive_control/'+g,positive>1e-6,positive)
real_industry(baseline,oldflow,'baseline',False);real_industry(cand,newflow,a.mode,a.mode in ('paris','joint'))
# This evidence belongs to a DIFFERENT, directed component scenario. Do not promote it
# to an unassisted world adoption, the same-research timeline, a 7-day order, or 1913 output.
if a.refinery_test_log:
    p=a.refinery_test_log; t=p.read_text(errors='strict');hashes[str(p)]=sha(p)
    name='batch3_refinery_existing_inventory_funded_installation'
    raw=re.findall(r'B3 directed ([^: ]+:[^ ]+): (\d+) milli machinery actually purchased for (\d+), installed for (\d+); (\d+) downtime days',t)
    successes=re.search(r'test result: ok\. (\d+) passed; 0 failed',t)
    case_ok=bool(re.search(r'test [^\n]*'+name+r'[^\n]*\.\.\. ok(?:\s|$)',t))
    # With --nocapture the harness can insert tracing between the test name and
    # "ok". A single exact case plus a terminal 1/0 summary is still attributable.
    scoped=case_ok or (name in t and successes and int(successes[1])==1 and len(raw)==1)
    if raw and scoped and successes:
        site,lot,pay,install,down=raw[0]
        verify('separate_directed_1913/paid_actual_retrofit',
            len(raw)==1 and site=='site:branobel' and all(int(n)>0 for n in (lot,pay,install,down)),
            dict(site=site,machinery_milli=int(lot),equipment_paid_centimes=int(pay),installation_paid_centimes=int(install),
                 downtime_days=int(down),controlled_date_and_knowledge=True,shared_world_research_cycle=False))
        if 'B3 directed actual posted shift:' in t:
            msg=re.findall(r'B3 directed actual posted shift:[^\n]+',t);optional('separate_directed_1913/first_shift_actual',True,msg[:1])
        else:
            why=re.findall(r'B3 directed first advanced shift stopped: ([^\n]+)',t)
            add('separate_directed_1913/first_shift_actual','NOT_PRODUCED' if why else 'UNVERIFIED',why or 'no first-shift receipt')
    else:add('separate_directed_1913/paid_actual_retrofit','UNVERIFIED','No uniquely attributable successful native test and positive paid lot/install/downtime line')
result=dict(observed_days=a.days,mode=a.mode,source_sha256=hashes,baseline_equipment=old,candidate_equipment=new,checks=checks,
            caution='UNVERIFIED is not a pass. Imports, inventory, installation, gross output and actual consumption are distinct.')
a.out.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
print(dict(Counter(c['status'] for c in checks)))
sys.exit(2 if any(c['status']=='FAIL' for c in checks) else 0)
