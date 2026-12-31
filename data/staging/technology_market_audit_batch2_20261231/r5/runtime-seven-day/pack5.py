from pathlib import Path
import sys,hashlib,zipfile,json
root=Path(__file__).resolve().parent; e=root/'evidence-r5'
day=int(sys.argv[1]);f=root/f'WWO-B2-R5-day{day}.zip'
def sha(p):
 h=hashlib.sha256()
 with open(p,'rb') as fp:
  while (b:=fp.read(2**20)):h.update(b)
 return h.hexdigest()
files=[e/f'day{day}.json',e/f'day{day}.wwob']
meta={'day':day,'baseline':'1fb9b25582e199c4465a72a1f8d14010d72ba38a','source':'R4 day2 WWOB, same observer binary','sha256':{p.name:sha(p) for p in files}}
with zipfile.ZipFile(f,'w',8,compresslevel=4) as z:
 for p in files:z.write(p,p.name)
 z.write(root/'r5-run.log','r5-run.log')
 if day==2:
  meta['restore_snapshot_matches_R4']=sha(files[0])==sha(root/'evidence/day2.json')
 else:
  with z.open('events.jsonl','w') as w:
   n=0
   for row in (e/'events.jsonl').open('rb'):
    try:d=int(json.loads(row)['day'])
    except (ValueError,KeyError):continue
    if d==day:w.write(row);n+=1
   meta['events']=n
 z.writestr('checkpoint.json',json.dumps(meta,indent=2))
print(f.name,f.stat().st_size,meta,flush=True)
