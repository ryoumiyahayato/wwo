from base import *
def pctv(u,v):return round(100*u/v,5) if v>1e-8 else ''
def table(headers,rows):
 return '| '+' | '.join(headers)+' |\n|'+'|'.join(['---']+['---:']*(len(headers)-1))+'|\n'+''.join('| '+' | '.join(map(str,row))+' |\n' for row in rows)
reasons={'OperatorStopped':'经营方停工','NegativeMargin':'负毛利','MissingMaterials':'缺料','NoFundedDemand':'无有效委托','ZeroMargin':'零毛利','InsufficientWorkingCash':'批发周转金不足','InsufficientLabor':'缺工','ResourceLimit':'资源受限','CapacityLimit':'产能受限','NegativeRoundedSurplus':'取整后亏损','InactiveOperator':'经营方失效','CreditSuspension':'信贷停业','Contested':'争夺中','Strike':'罢工','Removed':'撤销','SubsidySuspended':'补贴暂停','Other':'未记原因','MissingMarket':'无市场'}
def stopname(x):return reasons.get(x,x)
def run(z):return f"{z['run']}/{z['all']}" if z['all'] else '—'
def none(x):return '—' if not x else str(x)
def pc(z):return per(rate(z)) if z['fund']>1e-8 else '—'
def stockdays(g):
 v=t(g);avgord=avg([x['fund'] for x in v[-30:]])
 return v[-1]['stock']/avgord if avgord>1e-8 else None
def over(g):return sum(z['stock']>0 and z['stock']>cat[g]['target_stock_days']*z['fund']+0.001 for z in t(g))
def slow(g):return sum(z['stock']>=.001 and z['paid']<.001 for z in t(g))
def dry(g):return sum(z['openLocal']>=.001 and z['dom']-z['openLocal']<.001 for z in t(g))
def rowg(g):
 v=t(g);z=a[g];tgt=cat[g]['target_stock_days'];s=stockdays(g)
 r=next(((stopname(k)+str(v)) for k,v in stops[g].most_common() if k!='Run'),'—')
 return [n(g)+'（'+cat[g]['unit_name_zh']+'）']+[f"{q(stats[d,g]['op'])} / {pc(stats[d,g])}" for d in D]+[' · '.join(run(stats[d,g]) for d in D),r]
def rowb(g):
 z=a[g];s=stockdays(g)
 return [n(g),dry(g),sid(g),usd(g),count(g,'t_volume'),q(stats[1,g]['stock'])+' → '+q(stats[end,g]['stock']),('到期' if not goods90(g) else (f"{s:,.1f}" if s!=None else '—')+'/'+str(cat[g]['target_stock_days'])),over(g) if goods90(g) else '—',f"{z['up']}/{z['down']}",f"{z['ceil']}/{z['floor']}"]
def rows(g,d):
 z=stats[d,g];row=tape[d,g]
 cs=Counter(p[7] for p in pf[d,g] if p[7]!='Run')
 return [d,row['boundary'] if 'boundary' in row else daily[d-1]['boundary'],n(g),g,cat[g]['unit_name_zh'],z['prod'],z['dem'],z['cons'],z['unmet'],z['h'],z['hu'],z['free'],z['t_factory_net'],z['t_workshop_internal_excluded'],z['iu'],z['xb'],z['dom'],z['openLocal'],pctv(z['openLocal'],z['dom']),z['fund'],z['paid'],z['op'],pctv(z['op'],z['fund']),z['stock'],z['imp'],z['exp'],z['moving'],z['lots'],z['all'],z['run'],pctv(z['run'],z['all']),z['batches'],z['factory'],'、'.join(stopname(k)+str(x) for k,x in cs.most_common()),z['t_volume'],row['vwap'],z['bar'],z['bprice'] if z['bar']>0 else '',z['up'],z['down'],z['ceil'],z['floor'],z['dry'],z['def'],z['r_noStock'],z['r_noPrice'],z['r_noRoute'],z['r_cost'],z['r_book'],z['r_full'],z['r_cash'],z['r_enroute'],z['remote'],z['applied'],z['eff']]
pf=defaultdict(list)
for p in plants:
 for g in p[6]:pf[p[0],g].append(p)
def output():
 with open('市场逐日明细.csv','w',encoding='utf-8-sig',newline='') as f:
  w=csv.writer(f)
  head='日号,结算边界,商品,商品ID,单位,当日产出,居民需求,居民消费,居民未满足,居民付费购买,居民有资未购,救济,具名厂市场领料,作坊内耗,原料未满足,次班出口委托,剔除发运与出口委托后订单,本地订单缺口,本地缺口率%,总订单,已满足周转,总订单缺口,总缺口率%,期末库存,到货,发运,期末在途量,新运单数,注册厂,开工厂,开工率%,完成批次,具名厂产出,停工厂数分解,体检成交量,体检量加权价_生丁,行情历史量,行情历史量加权价_生丁,日涨6%地点,日跌4%地点,受上界限制地点,受下界限制地点,本地断供地点,本地有缺口地点,无外地余货,价格初筛未过,可达性筛空,路线及费用初筛未过,已订运,未订运且路径满载标记,未订运且预算不足记录,在途覆盖跳过,其中大宗最早到货超两日,收到有效参考,参考高于本地且有买单'.split(',')
  w.writerow(head)
  for g in cat:
   for d in days:
    w.writerow([round(x,6) if isinstance(x,float) else x for x in rows(g,d)])
 s=table(['商品与单位','D1 缺口 / 比例','D30','D60','D90','开工厂/注册厂，依次四日','首位停因及厂日'],[rowg(g) for g in cat])
 u=table(['商品','全断日','缺≥95%日','单地最长断供','成交日','D1 → D90 库存','末存天/目标','超目标日','日涨/跌停','受限上/下界'],[rowb(g) for g in cat])
 return s,u
if __name__=='__main__':output()
