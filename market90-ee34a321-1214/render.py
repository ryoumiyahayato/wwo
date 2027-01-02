from tables import *
import tables
out=Path('报告')
out.mkdir(exist_ok=True)
delta=pickle.load(open('delta.bin','rb'))
eff,xbid=pickle.load(open('used.bin','rb'))
def value(k,d=0):return sum((stats[d,g] if d else a[g])[k]*cat[g]['base_price_centimes'] for g in cat)
def row1(d):
 z=b[d] if d else total(b.values())
 f=daily[d-1] if d else None
 return ([f"D{d} · "+f['boundary'] if d else '90 天合计']+[per(ratio(value(k,d),value(j,d))) for k,j in [('op','fund'),('openLocal','dom'),('unmet','dem')]]+[f"{f['operating']}/422 · "+per(float(f['operating_pct'])) if d else "28,388/37,980 · 74.74%",str(z['def'])+' / '+str(z['dry']),str(z['lots'])+' / '+str(z['arr'])])
overview=table(['结算日','订单缺口率','去发运后缺口率','居民未满足率','开工厂 / 注册厂 · 开工率','有缺口 / 断供地点商品数','新大宗运单 / 到货'],[row1(d)for d in D+[0]])
def amount(v):
 if 0<abs(v)<0.001:return '<0.001'
 return q(v)
def show(z):return run(z)+' '+str(round(100*z['run']/z['all'],1))+'%' if z['all'] else '—'
def rowa(g):
 r=rowg(g)
 for i,d in enumerate(D):
  z=stats[d,g];r[i+1]=amount(z['op'])+' / '+pc(z)
 r[5]=' · '.join(show(stats[d,g]) for d in D) if a[g]['all'] else '—'
 return r
def row2(g):
 r=rowb(g);t1=total(delta[d,g]for d in days)
 r[4]=str(r[4])+' / '+str(slow(g))
 r[5]=amount(stats[1,g]['stock'])+' → '+amount(stats[90,g]['stock'])
 return r+[str(t1['six'])+' / '+str(t1['below'])]
def block(z,m=3):
 ls=Counter({k[6:]:v for k,v in z.items()if k.startswith('block_')})
 return '、'.join((dict(resource='资源上限',margin='非正毛利',LABOR='工时',CASH='现金',RESOURCE='其他限量').get(i,names.get(i,i)))+str(v)for i,v in ls.most_common(m))or '—'
def row3(g):
 z=a[g];ma='、'.join(n(k)+str(v)for k,v in miss[g].most_common(3))or '—'
 return [n(g),pc(z),per(ratio(z['unmet'],z['dem'])) if z['dem'] else '—',z['def'],f"{z['r_full']}/{z['r_cost']}/{z['r_noRoute']}",f"{z['r_book']}/{z['r_enroute']}",block(z),ma]
s=table(['商品与单位','D1 缺口 / 比例','D30','D60','D90','开工数/厂数及开工率，依次四日','首位停因及厂日'],[rowa(g) for g in cat])
u=table(['商品','无本地满足日','缺≥95%日','单地最长断供','成交日 / 有存无周转日','D1 → D90 库存','末存天/目标','超目标日','公式涨/跌停','受限上/下界','收涨6% / 跌超4%'],[row2(g)for g in cat])
v=table(['商品','订单缺口率','居民未满足率','本地缺口','满载标记/费用等/不可达','订运/在途覆盖','作坊主要限制及次数','具名厂所缺原料及厂日'],[row3(g) for g in cat])
deals=defaultdict(list); quotes=defaultdict(list)
for g in cat:
 for x in arrive[g]:
  if x[5]>0:deals[x[0],g].append((x[4]/x[5]-1)*100)
  if (x[1],x[2],g) in eff:quotes[x[0],g].append((x[4]/x[5]-1)*100)
def extra(g,d):
 z=stats[d,g];y=delta[d,g];e=deals[d,g];f=quotes[d,g]
 return [cat[g]['base_price_centimes'],cat[g]['target_stock_days'],z['prod']-z['dem']-z['iu']-z['t_workshop_internal_excluded']-z['t_factory_net'],z['invdelta'],z['smallholder'],z['invoices'],z['micro'],z['checks'],z['micheck'],z['r_outside'],z['r_mixed'],block(z,20),z['held'],z['arr'],z['taxed'],z['arrtax'],z['arrval'],z['val'],z['fees'],z['multileg'],z['hit'],z['dip'],y['to90'],y['six'],y['below'],z['t_invoice_volume'],z['t_invoice_cents'],z['t_invoice_vwap']if z['t_invoice_volume']else '',len(e),med(e)if e else '',med(list(map(abs,e)))if e else '',len(f),med(list(map(abs,f)))if f else '']
tables.output()
with open('市场逐日明细.csv',encoding='utf-8-sig',newline='')as f0,open(out/'市场逐日明细.csv','w',encoding='utf-8-sig',newline='')as f1:
 r=csv.reader(f0);w=csv.writer(f1);head=next(r)
 head[38:40]=['清算公式涨6%地点','清算公式跌4%地点']
 head[49]='未订运有路径满载标记'
 head[51]='在途覆盖跳过'
 head[52]='其中原定最早大宗到货超两日'
 head[53]='保留的到岸参考地点'
 head[54]='参考参与缺口定价地点'
 w.writerow(head+'目录基准价_生丁,目标库存天数,产出扣居民需求及原料需求_不含发运和运费,较上日库存变化,小农付费量,阶层购买行,其中千分之一单位行,有购买地点,其中合计千分之一单位地点,缺口未进主撮合记录,有候选失败未定因,缺口地作坊限制并列,期末滞留运单,到货批数,应税批数,到货应计关税_生丁,到货货款及运费_生丁,订运货值_生丁,订运运费_生丁,多段运单,首次从界内触上界地点,首次从界内触下界地点,清算前改到基准九折地点,昨收到今收涨6%地点,昨收到今收跌超4%地点,有发票量,有发票金额_生丁,有发票均价_生丁,到货匹配最低参考批数,到岸相对最低参考中位偏差%,到岸相对最低参考中位绝对偏差%,到货匹配参与定价参考批数,到岸相对参与定价参考中位绝对偏差%'.replace('首次从界内','从界内').split(','))
 for row in r:
  d=int(row[0]);g=row[3]
  if not stats[d,g]['t_volume']:row[35]=''
  w.writerow(row+[round(x,6)if isinstance(x,float)else x for x in extra(g,d)])
body=Path('body.md').read_text(encoding='utf8')
for k,h in [('OVERVIEW',overview),('SNAPSHOT',s),('LONG',u),('CAUSE',v)]:body=body.replace('{'+k+'}',h.rstrip())
(out/'市场完善清单.md').write_text(body,encoding='utf8')
print(overview,s[:400],u[:300],v[:300])