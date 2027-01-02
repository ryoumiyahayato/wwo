from base import *
print(end, daily[-1])
for d in D:
 print(d,dict((k,b[d][k]) for k in 'run all arrival lots arr transit held late invdelta up down hit ceil dip floor full full2 cash book'.split()))
print("name,缺单率,本地缺单率,居民缺,交易天,长期95,最久,期初>期末存,存/日均(末30),目标,开工,涨跌,封顶底,主停工")
for g in cat:
 z=a[g];v=t(g);last=v[-1];avgord=avg([x['fund'] for x in v[-30:]])
 print(n(g),' '.join([f'{rate(z):.1f}',f"{ratio(z['openLocal'],z['dom']):.1f}",f"{ratio(z['unmet'],z['dem']):.1f}"]) if z['fund'] else '----',count(g,'t_volume'),sid(g),usd(g),round(stats[0,g]['stock']),round(last['stock']),round(last['stock']/avgord,1) if avgord else '-',cat[g]['target_stock_days'],f"{z['run']}/{z['all']}",'/'.join(str(z[k]) for k in ['up','down','ceil','floor']),top(stops[g],2))
print(Counter(p[7] for p in plants))
print('other',[(k,len(v)) for k,v in other.items()]);print([len(allr(x)) for x in [arrive,match]])
print('account',[(k,c,f) for d,k,c,f,_ in other['A'] if d in [0,end]])
print('loans',other['L'][:1])
print('world',[(x[:-1],len(json.loads(x[-1]))) for x in other['W'] if x[0] in D+[0]])
print('counter',Counter(json.loads(r[-1])['status'] for r in other['C']))
print('freight',other['F'][-1][1][:650])
