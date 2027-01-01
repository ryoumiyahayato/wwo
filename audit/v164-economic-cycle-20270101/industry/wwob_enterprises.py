"""Selective, read-only WWOB v2 reader for trusted, build-matched study output only.
Same native binary tags as src/formal_save_binary.rs. Does not load a game or advance time.
Formal saves are opening-relative: only wholly newly populated day tables are read.
"""
import sys,struct,json,hashlib
from pathlib import Path
F={'transaction_id':0,'from_account_id':1,'to_account_id':2,'kind':3,'reference_id':4}
def read(path):
 b=Path(path).read_bytes()
 hdr,b=b.split(b'\n',1);assert hdr[:5]==b'WWOB\x02' and b[:5]==hdr[:5];p=5;sy=[];la=[]
 def u():
  nonlocal p
  x=0;s=0
  while 1:
   v=b[p];p+=1;x|=(v&127)<<s
   if v<128:return x
   s+=7;assert s<64
 def take(n):
  nonlocal p
  q=p;p+=n;assert p<=len(b);return b[q:p]
 def sym():
  i=u()
  if i==len(sy):
   k=u();n=k//2
   if not k%2: sy.append(take(n).decode())
   else:
    sy.append(None);sy[i]=':'.join((str(t-1) if (t:=u()) else sym()) for _ in range(n))
  return sy[i]
 def layout():
  i=u()
  if i==len(la): la.append([sym() for _ in range(u())])
  return la[i]
 def f():return struct.unpack('<d',take(8))[0]
 def price():
  v=int.from_bytes(take(4),'little');return v/1e6 if v else f()
 def val(keep=True):
  nonlocal p
  t=b[p];p+=1
  if t>=32:return t-32
  if t<=2:return (None,False,True)[t]
  if t==3:return u()
  if t==4:return ~u()
  if t in (5,13):return f()
  if t==6:return sym()
  if t==7:
   n=u()
   if keep:return [val() for _ in range(n)]
   for _ in range(n):val(False)
   return
  if t in (8,9):
   keys=layout()
   if keep:return {k:val() for k in keys}
   for _ in keys:val(False)
   return
  if t==10:
   n=u();return (n>>1)^(-(n&1))
  if t==11:
   mask=u(); planes=take(16*mask.bit_count())
   if keep:
    r=[0]*126
    for j,bit in enumerate(i for i in range(64) if mask&(1<<i)):
     plane=int.from_bytes(planes[16*j:16*j+16],'little')
     while plane:
      v=plane&-plane;r[v.bit_length()-1]|=1<<bit;plane^=v
    return r
   return
  if t==12:
   nx=0;r=[]
   for _ in range(u()):
    k=u();i=nx+(k>>3);nx=i+1;first=u();op=price();vol=f() if k&1 else u()/1000
    tail=None if not (k&6) else [u(),*([op]*3 if k&6==2 else [price(),price(),price()])]
    if keep:r.append([i,[first,op,vol,tail]])
   return r
  if t==14:
   n=u();return [None]*n if keep else None
  if t==15:
   mask=take(1)[0];return [u() if mask&(1<<i) else 0 for i in range(3)]
  if t==16:
   r={k:sym() for k in F};r.update(amount=val(),effective_minute=val(),denomination='denomination:formal_simulation_minor_v1',basis='GENERATED_SIMULATION_ASSUMPTION');return r
  if t==17:
   unit=sym();i=u();n=u();mi=u();return {'minute':mi,'change':{'kind':'anonymous_deaths','unit':unit,'cohort':i-1 if i else None,'members':n}}
  if t in (18,19):return [sym(),t==19]
  raise ValueError((p,t))
 assert take(1)==b'\x07';n=u();assert n==6
 for _ in range(3):val(False)
 assert take(1)==b'\x08'
 out={};keep={'enterprises'}
 for k in layout():
  v=val(k in keep)
  if k in keep:out[k]=v
 for _ in range(4,n):val(False)
 assert p==len(b);return out
