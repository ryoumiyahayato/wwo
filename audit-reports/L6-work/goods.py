"""Static resource ceilings on 1900-01-01 and catalogue comparisons."""
from commodities import *
t=load(R/'data/world_map/historical/district_resources_1900.json')
slot=defaultdict(dict)
for k,g,_ in t['sites']:slot[k][g]=t['site_daily_limits'][g]
cal=t['strategic_calibration']
for r in cal['minerals']:
    slot[r['admin_id']][r['commodity_id']]=r['capacity_ceiling_milli']*r['available_1900_bp']//10000/1000
profile={}
for r in cal['renewables']:
    for k in r['districts']:profile.setdefault((k,r['commodity_id']),(r['capacity_bp'],r['available_1900_bp']))
crops=set('wheat rye potatoes maize rice pulses oilseeds sugar raw_cotton tobacco raw_silk jute'.split())
def nearest(x):return int(math.copysign(math.floor(abs(x)+.5),x))
base=defaultdict(float)
X=defaultdict(float)
zones=defaultdict(lambda:[0,0,0,0])
for k,pol,lon,lat,c,f,p,s in t['districts']:
    a0,b0=nearest(lon*1000),abs(nearest(lat*1000))
    q={g:v for g,v in slot[k].items() if not (g in 'wheat rye potatoes maize rice pulses oilseeds raw_cotton tobacco raw_silk jute tea coffee cocoa'.split() and c<=0 or g=='wool' and p<=0 or g=='natural_rubber' and f<=0)}
    def add(g,z,rate):
        fac,av=profile.get((k,g),({'natural_rubber':0,'raw_cotton':1000}.get(g,10000),10000))
        lim=nearest(z*100)*rate//100*fac//10000*av//10000
        if lim>0:q[g]=q.get(g,0)+lim/1000
    if b0<67000:
        if b0>23000:add('wheat',c,320)
        if b0>34000:add('rye',c,120)
        if b0>18000:add('potatoes',c,1200)
        if b0<48000:add('maize',c,380)
        if b0<43000:add('rice',c,850 if 60000<a0<150000 else 150)
        add('pulses',c,120)
        add('oilseeds',c,150)
        if b0<40000:add('raw_cotton',c,90);add('tobacco',c,45)
        if b0<42000 and 65000<=a0<145000:add('raw_silk',c,12)
        if b0<32000 and 60000<=a0<130000:add('jute',c,75);add('tea',c,45)
        if b0<24000:add('coffee',c,75)
        if b0<16000:add('cocoa',c,40);add('natural_rubber',f,4)
    add('timber',f,220)
    add('livestock',p,30)
    add('wool',p,45)
    add('fish',s,3000)
    if b0<45000:add('salt',s,3000)
    q['sugar']=c*(4.8 if b0<35000 else 1.2 if b0<60000 else 0)/10
    for g,v in q.items():
        base[g]+=v
        if g in crops and v>0:zones[g][0 if lat>=23.5 else 1 if lat>=0 else 2 if lat>-23.5 else 3]+=1
        ice=clamp(nearest(abs(lat)*10)-(860 if lat<0 else 570),0,50)
        scale=0 if g in crops else {'wool':int(abs(lat)<23.5),'timber':1+.25*92/90 if lat>=45 else 1,'fish':(50-ice)/50}.get(g,1)
        X[g]+=v*scale
milk=next(i['units'] for r in a['recipes'] if r['recipe_id']=='farm_livestock' for i in r['outputs'] if i['commodity_id']=='milk')
X['milk']=X['livestock']*milk
base['milk']=base['livestock']*milk
for i,g in goods.items():
    d=g['base_demand'];u=g['gross_demand'];h=d or u
    g.update(resource_ceiling=X.get(i),coverage_upper=X[i]/h if i in X and h>0 else None,coverage_basis='D' if d else 'U' if u else None)
    if i in X:print(i,*(round(x,5) for x in [base[i],X[i],d,u,h*59-g['opening_inventory'],g['opening_inventory']/h if h else 0]),g['coverage_upper'])
(W/'commodities.json').write_text(json.dumps(goods,ensure_ascii=False,indent=2),encoding='utf8')
tier=load(R/'data/alpha/household_demand_1900.json')['commodities']
linked={i for i,g in goods.items() if i in tier or g['category']=='local_service'}
for product,outputs,ins in reversed(order):
    if linked.intersection(outputs):linked.update(ins)
def inv(i):
    if goods[i]['category']=='local_service':return '清'
    mode='留' if tier.get(i)=='survival' or i not in linked else '调'
    return mode+('·谷' if i in ('wheat','rye','maize','rice') else '·余' if i in ('pulses','oilseeds','tobacco','raw_cotton','jute','potatoes','sugar') else '')
def num(v):
    if v is None:return '—'
    return f'{v:,.3f}'.rstrip('0').rstrip('.')
def red(s):return '🔴 <span style="color:#c53030">'+s+'</span>'
def cite(s):return chr(96)+s+chr(96)
names={r['recipe_id']:r['name_zh'] for r in a['recipes']}
names.update(primary='当地采产',sugar_refinery='鲜料制糖',farm_livestock='牧场')
doc=[]
out=doc.append
out("""## 1　67 种商品的日需求、日供给与来源

**67 种均有生产路径。** 48 条商品配方覆盖 50 种商品，16 种走当地采产工序，糖单独精炼。33 种有目录直接需求，另有 30 种只在逆推上游时出现。黑麦、稻米、轻武器、弹药在两种口径下均为零。黑麦和稻米可用于替代，军需另有采购渠道。

**1 月 1 日有 10 种新增产量上限低于对应需求的 30%。** 其中 4 种有直接需求，6 种只有上游需求。它们的收获窗口都未开始。黑麦、稻米同样没有当季新收，但分母为零，不计短缺率。首日仍可动用库存。鲜奶独占牧场时覆盖目录直需的上限为 122.47%。

| 字段 | 读法 |
|---|---|
| D、U | D 为 151 个经济单位的目录日需求。U 从 D 逆推，含直接量和扣除同批联产后所需的上游投入。两列不能相加。|
| X | 开局单品资源日上限。0 表示当日该资源支持的新增量为零。横线表示加工或服务无独立资源额度。|
| Z | 72 家具名厂按启用生产线满班的登记日产能。0 表示厂表无该产物。地区作坊和按市场增设的工厂另计。采产厂共用 X，不可把 Z 加到 X。|
| 日供给覆盖 | 先用 D，D 为 0 时用 U，分母写在格内。有资源上限时，新增产量介于 0 与 X，覆盖上限为 X ÷ 分母。🔴 表示上限严格低于 30% 或没有生产来源。“未定”表示没有全体工厂、作坊当日批数，无法判定是否低于 30%。|
| I₀ | 分仓前存量。留、调、清分别对应原量保留、按当地篮子调整、服务当班清零。谷、余是上季库存处理规则。|
| 来源 | 数对依次为单批产量和基准人时。商、地后的数字是文件行号。商品名旁标目录定义行。单位沿用各商品，D、U、X、Z 均按日计。|

“商”指 §data/alpha/commodity_market_1900.json§。“地”指 §rust/strategic-host/src/formal_macro/local.rs§。登记厂用料和产线位置见第 2 节。表内保留三位小数，比例和缺口用未舍入数计算。

|商品及单位|D|U|X|Z|日供给覆盖|I₀|来源　每批产量 / 人时|
|---|---:|---:|---:|---:|---|---:|---|""")
for i,g in goods.items():
    d=g['base_demand'];u=g['gross_demand'];z=g['named_capacity'];h=d or u
    cap=g['coverage_upper']
    status='无分母' if h==0 else g['coverage_basis']+' '+('未定' if cap is None else '0%' if cap==0 else f'0–{cap*100:,.2f}%')
    if cap is not None and cap<.30 or not g['routes']:status=red(status)
    src='<br>'.join(f"{names[r['id']]} {num(r['units'])}/{num(r['hours'])} {r['loc']}" for r in g['routes'])
    out(f"|{g['name']}（{g['unit']}）<br>{cite(i)} 商{g['source_line']}|{num(d)}|{num(u)}|{num(X.get(i))}|{num(z)}|{status}|{num(g['opening_inventory'])} {inv(i)}|{src}|")
out("""
### 1.1　首次收获前的存量差额

公历 1900 年不是闰年。1 月和 2 月共 59 天。北半球对应当地 1、2 月，南半球对应当地 7、8 月。两者都不是秋收季，也不在热带春收季。全球最早可收获日是 3 月 1 日，北温带要到 9 月 1 日。59 天只覆盖全球最短空窗，不能保证各地 3 月 1 日到货。见 §calendar.rs:6–22§、§l0_seasons.rs:51–65,125–169§、§formal_bootstrap/economic_population.rs:33–37,121–129§。

下表固定目录日量。直需项只扣 D，链需项只扣 U。差额 = 59 × 日量 − I₀，正值为分仓前存量不足，负值为余量。覆盖天数 = I₀ ÷ 日量。缺口率 = max(差额, 0) ÷ 59 天日量合计。每行单位均为吨。

|商品|口径|日量|59 × 日量|减 I₀|差额|覆盖天数|缺口率|
|---|---|---:|---:|---:|---:|---:|---:|""")
short=[(i,g) for i,g in goods.items() if g['coverage_upper']==0]
for i,g in sorted(short,key=lambda v:(-v[1]['base_demand'],-v[1]['gross_demand'])):
    h=g['base_demand'] or g['gross_demand'];stock=g['opening_inventory']
    out(f"|{g['name']}|{g['coverage_basis']}|{h:,.6f}|{59*h:,.2f}|{stock:,.2f}|{59*h-stock:,.2f}|{stock/h:,.4f}|{max(0,1-stock/(59*h)):.4%}|")
total=sum(g['base_demand'] for _,g in short)
stock=sum(g['opening_inventory'] for _,g in short if g['base_demand']>0)
out(f"\n四项直需合计每日 {total:,.6f} 吨。59 天共需 {59*total:,.2f} 吨，减去 I₀ 合计 {stock:,.2f} 吨，差 **{59*total-stock:,.2f} 吨**。这里只比较目录日量和原始存量。当地订单、分仓、上季存粮、替代和损耗会改变结果。调运改变货物所在市场，全球汇总不能把同一批货再记一次。")
out("""
**逐品种收获月。** 地区按原始纬度分组。下表数字为该组有正基础额度的政区数。北非热带指北纬 23.5° 及以北，南非热带指南纬 23.5° 及以南。赤道计入北热带。月数按公历，不按当地换算后的月份。收获须另满足当期可用工时、产地及天气条件。糖统计当班甘蔗和甜菜。见 §formal_macro/resources.rs:255–301,522–530,749–755§、§resource_geography/endowments.rs:62–136§、§l0_seasons.rs:51–65,125–169§。

|作物|北半球非热带<br>9–11 月|北热带<br>3–5、9–11 月|南热带<br>3–5、9–11 月|南半球非热带<br>3–5 月|
|---|---:|---:|---:|---:|""".replace('北非热带','北半球非热带').replace('南非热带','南半球非热带'))
for i in goods:
    if i in crops:out('|'+('甘蔗、甜菜' if i=='sugar' else goods[i]['name'])+'|'+'|'.join(f'{n:,}' for n in zones[i])+'|')
out("""
**上季结转。** 1899 年秋收作物平均库龄为 31 + 91 ÷ 2 = 76.5 天，南半球非热带为 214 + 92 ÷ 2 = 260 天。各地先给小麦、黑麦、稻米、玉米分工时。四种谷物净余 = max(0, 收获量 × (1 − 日损率)^库龄 − 当地日量 × 库龄)。取净余与储备目标量的较小值，再与已有存量取大，分至货架、公储和私储。缺原料时，磨粉可在小麦、黑麦、玉米、稻米间选择同质量单位且扣除住户所需仍够一批的原料。见 §formal_macro/resources.rs:547–579§、§formal_macro/local/seasonal.rs:178–212§、§formal_macro/local.rs:1832–1844§。

**产地余货。** 剩余工时乘小农占比，且须有短途运输条件。日损率按基点除以 10,000。马铃薯 80、豆类 12、四种谷物和油料 5、糖和烟草及原棉和黄麻 8。每批留存比 s = (1 − 日损率 r)^库龄。用量按该批占总产量的比例分摊。净余 = max(0, 批量 × s − 分摊日量 × (1 − s) ÷ r)。库存上限为分摊日量乘目标天数。马铃薯、糖、豆类、烟草目标天数 = ((1 − r)^(-距下次收获天数) − 1) ÷ r，油料、原棉和黄麻取目录目标天数与 30 的较小值。日损为零时分别用实际库龄和距收获天数。各批取净余与上限的较小值后合计，扣货架、短途运输中两阶段货物、私储、救济和已付厂料，正差额才入产地仓。生丝不在这七种之内。见 §formal_macro/resources.rs:579–609§、§formal_macro/local/seasonal.rs:18–22,98–177§、§formal_macro/warehouse.rs:21–39§、§formal_bootstrap/opening.rs:726–739§。

**糖。** 每吨成品需当班 10 吨鲜料、0.5 吨煤和 160 基准人时。低纬甘蔗、温带甜菜按耕地每平方公里 4.8、1.2 吨鲜料设基础额度。绝对纬度按千分度取整，35° 起切到甜菜，60° 起额度为零。1 月和 2 月鲜料上限均为零。锅炉在库存和可制批数满足替换条件时可改烧原木，按热值每吨成品折 0.5 × 25,800 ÷ 15,600 = 0.826923 吨原木。鲜料不能跨班保存。上季只结转成品糖。当地煤产能扣除其他用量和已占库存后才能支持上季制糖。每吨另占 0.5 × 12 = 6 采煤人时。1、2 月可动用成品库存或调入。见商 6–9，§formal_macro/fuel_energy.rs:5–13§、§formal_macro.rs:165–168§、§resource_geography/endowments.rs:82–93§、§formal_macro/local.rs:559,595–598,683–694,1845–1878,2432–2435,2511–2520§、§formal_macro/resources.rs:585–598§、§formal_macro/local/seasonal.rs:108–118§。

**鲜奶与肉用牲畜。** 每平方公里牧场日额度为 0.030 百头，逐区取整和校准后合计 102,908.529 百头。每百头额度可产 6 吨奶，或产 1 百头牲畜和 0.2 吨生皮。独占牧场时鲜奶每日最多 102,908.529 × 6 = 617,451.174 吨。鲜奶链需为 504,161.054 + 24,939.651 × 0.14 = 507,652.605 吨/日。鲜肉链需为 122,814.885 吨/日。合用牧场需要 507,652.605 ÷ 6 + 122,814.885 ÷ 12 = 94,843.341 百头/日。合计额度余 **8,065.188 百头/日**。两种单项上限不能同时实现。人时、产地与配送仍会限制到货。见商 1177、1251、1949，§resource_geography/endowments.rs:119–135§、§formal_macro/local.rs:609–616,659–679,728–735§、§formal_enterprise/market_production.rs:242–248§。

**鱼类。** 渔业每批产 8 吨，需 500 × 8 = 4,000 基准人时。海岸每公里基础额度 3 吨/日。1 月从北纬 57° 和南纬 86° 起按冰情减容，每向极地增加 0.1° 减 2 个百分点，最低为零。冰情使开局额度从 104,942.190 降至 95,372.797 吨/日，减少 9,569.393 吨/日。另有罐藏投入，U 达 44,467.113 吨/日。鲜肉与鱼可按库存改用单一原料。额度超过 U 不能保证有足额人时、资金和本地到货。见商 1197、1276，§l0_seasons.rs:195–210§、§formal_macro/resources.rs:40–75§、§formal_macro/local.rs:1817–1831§、§formal_enterprise/market_production.rs:218–232§。

### 1.2　数量计算及可确定的范围

**人口与需求。** §data/alpha/historical_world_economy_1900/countries_compact.json:1§ 的 151 行合计 1,595,074,246 人。各行 d = 每百万人基础量 × 人口 / 1,000,000 × clamp(1 + (clamp(人均 GDP / 2,200, 0.25, 3) − 1) × 收入弹性基点 / 10,000, 0.3, 3.5)。clamp 表示截到两端值之间。D = Σd。见 §formal_bootstrap/opening.rs:56–68,88–95,398–402,528–530,1261–1306§、§formal_population/opening.rs:608–610§、§formal_macro.rs:439–452,2290–2295§。

U 按开局分仓前的全球 D 套用当地作坊备料算法。逆序处理有投入的工序。首产物与没有独立主产线的副产物各取 max(0, 累计需求 − 已安排联产量) ÷ 单批产量，取最大批数。逐一记入该批全部产出和上游投入。鲜奶与牲畜分开。U 不含 72 厂独立满班耗用及运行时替料。煤炭 U − D = 80,311.668 − 6,357.930 = 73,953.738 吨/日。当地实际分仓对各市场分别以当地篮子逆推，不能用全球 U 替代。上季结转另按首产物逆推。见 §formal_population/workforce.rs:63–85§、§formal_macro/local.rs:556–598,634–738,981–1020§、§formal_macro/local/seasonal.rs:122–130§。

**存量。** 电力服务分仓前 I₀ = 0，其余 I₀ = Σmax(d × (8 + 22f), 40f)。煤、铁矿、铜矿、原油、原木的 f 取对应指数 / 70，限 0–2.5。农业食品及农业原料取农业指数 / 100，限 0.05–2.2。工业中间品、资本品、大众制造品、加工食品、军品取工业指数 / 100，限 0.03–2.4。其余取两指数均值 / 100，限 0.05–1.8。分仓后，生存品和未连到消费链的商品保留原口径。其余关联商品在有居民、目标天数为正且未认购为厂料时，用当地篮子逆推日量乘 min(目标天数, 8 + 22f) 重置。货运在当班结算前清零。电力只能在当地当班使用，余量在结算时清零。见 §formal_macro.rs:439–452,2273–2286§、§formal_bootstrap/opening.rs:613–630§、§formal_macro/local.rs:981–1044,1778–1795,2117§、§data/alpha/household_demand_1900.json§。

**资源额度。** §data/world_map/historical/district_resources_1900.json:330,9054–9055,9151–9153,12140§ 含 8,722 个政区。按地区与商品去重。矿产校准替换旧额度，取 ⌊容量千分量 × 1900 年可用基点 / 10,000⌋ ÷ 1,000。可再生资源按面积或海岸长度取百分位整量，按单产、产能基点、可用基点逐次向下取整至千分单位，再乘季节系数。食盐含盐矿和沿海蒸发。1 月非热带无剪羊毛，北纬 45° 及以北林场系数为 1 + 0.25 × 92 / 90。X 不扣共享工时、机器、订单和采运成本。见 §formal_macro/resources.rs:40–75,162–203,215–302,522–531,652–678,735–853§、§resource_geography/endowments.rs:62–136§、§mineral_lifecycle/opening.rs:57–93§、§mineral_lifecycle.rs:83–104,146–177§。

**实际订单与供给。** 地方居民篮按年龄成人当量、城乡和习惯计算，年量除以 365，另受人口池和可用人数约束。自产自用、救济、私储、价格、钱包和替代影响净购买。成交量不能直接取 D。见 §formal_population/households.rs:98–134,256–339§、§formal_bootstrap/administration/markets.rs:830–859,888–896§、§formal_bootstrap/economic_population.rs:112–154§、§formal_household/demand.rs:45–76,119–166§。

作坊日产量为单批产量乘当日实批。基本品用当日计划量，服务用计划与已资助订单的较大值，其他用已资助订单。另计已付采购、出口与上游材料订单。单品计划先乘季节系数和 clamp(1.25 − 0.25 × 库存 / 缓冲目标, 0, 1.25)，扣已交厂货后取正差再除以单批产量。联产取最大批数，再受毛利、仓容、工资、实料和共享资源限制。具名厂还受委托和垫款约束。未取得同版逐市场订单与日结实批，无法用 Z 还原全球产出。见 §formal_macro/local.rs:1915–1942,2164–2229,2250–2286,2358–2442,2511–2568,2998–3001§、§formal_enterprise/market_production.rs:597–654,727–784,806–871,987–993§。
""")
(W/'goods.md').write_text('\n'.join(doc).replace('§',chr(96)),encoding='utf8')
