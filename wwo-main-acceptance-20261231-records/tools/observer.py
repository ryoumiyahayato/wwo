import argparse,json,os,sys,time,types,traceback
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('--repo', required=True,type=Path)
p.add_argument('--exe', required=True,type=Path)
p.add_argument('--data', required=True,type=Path)
p.add_argument('--output', required=True,type=Path)
p.add_argument('--profile',required=True)
p.add_argument('--resume',action='store_true')
a=p.parse_args()
a.output.mkdir(parents=True,exist_ok=False)
a.terrain_candidate=None
sys.path.insert(0,str(a.repo/'rust'/'strategic-host'/'tools'))
sys.dont_write_bytecode=True
from capture_z7_pages import Observer
os.environ['WWO_LOCAL_PERF']='1'
os.environ['RAYON_NUM_THREADS']='4'
def brief(r):
    s=r['state']; session=s.get('session')
    if session:
        session={k:session.get(k) for k in ('player','time','total_minutes','paused','speed','finance','market','message_count','slots')}
        if session.get('market') and isinstance(session['market'],dict):
            session['market']={k:v for k,v in session['market'].items() if not isinstance(v,(dict,list)) or k in ('selected','goods','center')}
    return {k:s.get(k) for k in ('date','mode','center','mpp','viewport','window','selection','workspace','menu','lobby','feedback','presentation','transport_selection')} | {'session':session,'extra':r.get('extra')}
with Observer(a,a.output,play=True,foreground=True,log_path=a.output/'game.log',extra_args=('--resume',) if a.resume else ()) as host:
    print(json.dumps({'launched':host.process.pid,'profile':a.profile,'output':str(a.output)},ensure_ascii=True),flush=True)
    n=0
    for line in sys.stdin:
        try:
            req=json.loads(line)
            action=req.pop('action')
            timeout=req.pop('timeout',45)
            if action == 'run-until':
                target=int(req['target_minutes'])
                started=host.ask('status',timeout=15)['state']
                c=started['session']
                if not c or not c['paused'] or not (c['total_minutes']<target<=c['total_minutes']+4320):
                    raise RuntimeError('Requires paused initialized normal session and bounded target; starts exact 4x via normal 4 key')
                samples=[]
                before=time.perf_counter()
                deadline=before+min(timeout,180)
                host.ask('key',value='4',timeout=20)
                try:
                    while time.perf_counter()<deadline:
                        t=time.perf_counter()
                        status=host.ask('status',timeout=35)['state']
                        sc=status['session']
                        samples.append({'sample_wall_s':time.perf_counter()-before,'ask_ms':(time.perf_counter()-t)*1000,'time':sc['time'],'total_minutes':sc['total_minutes'],'paused':sc['paused'],'speed':sc['speed'],'window':status['window'],'frames':status['presentation']['frames']})
                        if sc['paused'] or sc['speed']!=4 or not status['window']['focused'] or not status['window']['visible']:
                            raise RuntimeError('4x normal foreground session stopped or focus lost')
                        if sc['total_minutes']>=target: break
                        time.sleep(.20)
                    else: raise TimeoutError('bounded 4x run timed out')
                finally:
                    status=host.ask('status',timeout=35)['state']
                    if status.get('session') and not status['session']['paused']:
                        host.ask('key',value='0',timeout=35)
                    n+=1
                    end=host.ask('status',timeout=35)
                    (a.output/f'{n:03d}-run-until.json').write_text(json.dumps({'samples':samples,'start':started,'end':end},ensure_ascii=False,indent=2),encoding='utf-8')
                    print(json.dumps({'n':n,'action':'run-until','target':target,'samples':len(samples),'result':brief(end)},ensure_ascii=True),flush=True)
                continue
            if action not in {'status','capture','click','key','wheel','focus','quit','timing','hover','home','north','terrain-samples'}: raise ValueError('Not a permitted normal observation action')
            rsp=host.ask(action,timeout=timeout,**req)
            n+=1
            (a.output/f'{n:03d}-{action}.json').write_text(json.dumps(rsp,ensure_ascii=False,indent=2),encoding='utf-8')
            print(json.dumps({'n':n,'action':action,'result':brief(rsp)},ensure_ascii=True),flush=True)
            if action=='quit': break
        except Exception as e:
            print(json.dumps({'error':repr(e)},ensure_ascii=True),flush=True)
            if host.process.poll() is not None: break


