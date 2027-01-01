# Compile only on explicitly assigned single light-weight token, reusing the pinned compiler/archives.
import pathlib,re,shlex,subprocess,json,time,os
h=pathlib.Path(__file__).resolve().parent
l=pathlib.Path(os.environ['WWO_REFERENCE_BUILD_LOG']).read_text()
cmd=shlex.split(re.findall(r"`(rustc --crate-name r1observer [^\n]*?)`",l)[-1])
for mode in ['baseline','candidate']:
 argv=[os.environ.get('RUSTC','rustc'),'--edition=2021','--crate-name','wwo_tech_receipt','-C','debuginfo=0','-C','codegen-units=1',str(h/'rust/strategic-host/src/main.rs'),'-o',str(h/mode)]
 if mode=='baseline':argv+=['--cfg','baseline']
 for i,item in enumerate(cmd):
  if item=='-L' and cmd[i+1].startswith('dependency='):argv+=cmd[i:i+2]
  if item=='--extern' and cmd[i+1].startswith(('serde=','serde_json=','rayon=')):argv+=cmd[i:i+2]
 print(json.dumps(argv),flush=True)
 t=time.time();subprocess.run(argv,check=True);print('elapsed_compile_s',time.time()-t,flush=True)
 run=subprocess.run([str(h/mode)],capture_output=True,text=True)
 print(run.stdout,run.stderr, 'exit',run.returncode,flush=True)
 if mode=='baseline':
  assert run.returncode==101 and 'long disputed=false: actual same-day shift evidence' in run.stderr, 'baseline must fail on intended exact long-ticket assertion'
 else:assert run.returncode==0
