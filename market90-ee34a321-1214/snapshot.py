import subprocess,tarfile,io
from pathlib import Path
d=Path(__file__).parent
r=Path('rust/strategic-host')
p=r/'target'
p.mkdir()
a=tarfile.open(fileobj=io.BytesIO(subprocess.check_output(['git','archive','--format=tar','ee34a321:rust/strategic-host/src'])))
a.extractall(p,filter='data')
(d/'files.txt').write_text('\n'.join(m.name for m in a if m.isfile()),encoding='utf8')
s=(d/'collect.py').read_text().replace("r=Path('rust/strategic-host/src')","r=Path('rust/strategic-host/target')").replace(" t=(d/(p.name+'.before')).read_text(encoding='utf8')"," t=b.decode('utf8').replace('\\r\\n','\\n')")
(d/'instrument.py').write_text(s,encoding='utf8')
exec(s)
with (r/'examples/market_ee34a321_90.rs').open('x',encoding='utf8') as f:f.write('include!("../target/lib.rs");\n')
