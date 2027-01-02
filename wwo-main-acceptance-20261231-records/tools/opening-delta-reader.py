import sys,json,struct,hashlib
from pathlib import Path
NEED='adelaide_oil_press'
class Decoder:
 def __init__(self, raw):
  i=raw.index(b'\n')+1
  self.header=json.loads(raw[5:i]); assert raw[i:i+5]==b'WWOB\x02'
  self.buf=raw; self.i=i+5; self.s=[]; self.layouts=[]; self.hits=[]
 def b(self): x=self.buf[self.i]; self.i+=1; return x
 def take(self,n): i=self.i; self.i+=n; assert self.i<=len(self.buf); return self.buf[i:self.i]
 def n(self):
  n=0;s=0
  while True:
   b=self.b();n|=(b&127)<<s
   if b<128:return n
   s+=7;assert s<=63
 def sym(self):
  i=self.n()
  if i==len(self.s):
   c=self.n(); size=c>>1
   if c&1:
    self.s.append('')
    parts=[]
    for _ in range(size):
     n=self.n();parts.append(str(n-1) if n else self.sym())
    self.s[i]=':'.join(parts)
   else:self.s.append(self.take(size).decode())
  return self.s[i]
 def lay(self):
  i=self.n()
  if i==len(self.layouts): self.layouts.append([self.sym() for _ in range(self.n())])
  return self.layouts[i]
 def price(self):
  u=struct.unpack('<I',self.take(4))[0];return u/1e6 if u else struct.unpack('<d',self.take(8))[0]
 def v(self, path=(), keep=False):
  t=self.b()
  if t==0:return None
  if t in (1,2):return t==2
  if t>=32:return t-32
  if t==3:return self.n()
  if t==4:return ~self.n()
  if t in (5,13):return struct.unpack('<d',self.take(8))[0]
  if t==6:return self.sym()
  if t==10:
   n=self.n(); return (n>>1)^-(n&1)
  if t==14:
   n=self.n();return [None]*n if keep else None
  if t==15:
   mask=self.b();return [self.n() if mask&(1<<i) else 0 for i in range(3)]
  if t==11:
   used=self.n()
   while used: self.take(16);used&=used-1
   return None
  if t==12:
   for _ in range(self.n()):
    k=self.n();self.n();self.price()
    if k&1:self.take(8)
    else:self.n()
    if k&6:self.n()
    if k&6==4:self.price();self.price();self.price()
   return None
  if t==17:
   return [self.sym(),self.n(),self.n(),self.n()]
  if t in (18,19):return [self.sym(),t==19]
  if t==16:
   vals=[self.sym() for _ in range(5)]; amt=self.v(path,True); minute=self.v(path,True)
   if any(NEED in x for x in vals) and ('market_subscription:' in vals[0] or 'market_material:' in vals[0]):
    self.hits.append(dict(path=path,receipt=vals,amount=amt,minute=minute))
   return [vals,amt,minute] if keep else None
  if t==7:
   n=self.n()
   if n==0:return [] if keep else None
   first=self.v(path+(0,),keep)
   matching=isinstance(first,str) and NEED in first
   if matching or keep:
    arr=[first]+[self.v(path+(j,),True) for j in range(1,n)]
    if matching and len(self.hits)<80:self.hits.append(dict(path=path,record=arr))
    return arr
   for j in range(1,n):self.v(path+(j,),False)
   return None
  if t in (8,9):
   keys=self.lay(); obj={} if keep else None
   for k in keys:
    wanted=NEED in k
    p=path+(k,)
    v=self.v(p,keep or wanted)
    if wanted and len(self.hits)<80:self.hits.append(dict(path=p,value=v))
    if keep:obj[k]=v
   return obj
  raise ValueError((t,self.i,path))
for name in sys.argv[1:]:
 p=Path(name);raw=p.read_bytes();d=Decoder(raw);d.v()
 assert d.i==len(raw),(d.i,len(raw))
 print(json.dumps({'path':str(p),'sha256':hashlib.sha256(raw).hexdigest(),'header':d.header,'raw_delta_matches':d.hits,'note':'Raw binary delta only. Unchanged opening values can be absent; do not treat absence as a missing account.'},ensure_ascii=False),flush=True)

