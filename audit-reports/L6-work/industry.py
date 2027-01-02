"""Read-only 1900 historical industry tables. Writes only this section in the audit folder."""
from pathlib import Path
from collections import Counter,defaultdict
from fractions import Fraction
import json,re
out=Path(__file__).resolve().parent
root=out.parents[1]/'wwo-population-foundation-v32'
def read(fn): return json.loads((root/fn).read_text(encoding='utf-8-sig'))
def lines(fn, key):
    pat=re.compile(r'"'+key+r'":\s*"([^"]+)"')
    return {m[1]:i for i,s in enumerate((root/fn).read_text(encoding='utf-8-sig').splitlines(),1) if (m:=pat.search(s))}
sf='data/world_map/historical/industrial_enterprises_1900.json'
pf='data/alpha/tech_pm_1900_1925.json'
cf='data/alpha/commodity_market_1900.json'
I,M=read(sf),read(cf)
SL,PL=lines(sf,'key'),lines(pf,'id')
P=read(pf)
A=read("data/tech_v2/industrial_methods_1900.json")
R={r["recipe_id"]:r for r in M['recipes']}
routes=json.loads((out/'commodities.json').read_text(encoding='utf-8-sig'))
PM={m['id']:m for m in P['methods']+A['methods']}
sites=I['sites']
rust=root/'rust/strategic-host/src'
# tech_pm/mod.rs:183–188 registers a dedicated arsenal order using the machine line's bill.
PM['arms_factory.field_sets']=dict(PM['machine_works.ground'],id='arms_factory.field_sets',recipe='arms_factory')
heat={k:int(v.replace('_','')) for k,v in re.findall(r'"(\w+)" => ([\d_]+),',(rust/'formal_macro/fuel_energy.rs').read_text(encoding='utf-8'))}
def replace_fuel(q):
    return (q*heat['coal']+heat['timber']-1)//heat['timber']
def goods(r,io): return {g['commodity_id']:round(g['units']*1000) for g in r[io]}
G={g['commodity_id']:g for g in M['commodities']}
groups=defaultdict(list); demand=Counter();supply=Counter();stock=Counter();buyers=defaultdict(set);makers=defaultdict(set)
for s in sites:
 p=PM[s['recipe']]; q=s["daily_capacity"]*p["batches_per_day"]; s['q']=q; groups[s['recipe']].append(s)
 s['i']={k:v*q for k,v in p['inputs_milli'].items()}; s['o']={k:v*q for k,v in p['outputs_milli'].items()}; s['w']={k:v for k,v in s['opening_stock_milli'].items() if k!='electricity_service'}
 demand.update(s['i']);supply.update(s['o']);stock.update(s['w'])
 for g in s['i']:buyers[g].add(s['key'])
 for g in s['o']:makers[g].add(s['key'])

def amt(n):
    return f'{n/1000:,.3f}'.rstrip('0').rstrip('.')
def n(g): return G[g]['name_zh']
def terms(d): return '、'.join(n(g)+amt(v) for g,v in d.items()) or '无'
def goodslist(a): return '、'.join(map(n,sorted(a))) or '无'
def identified(a): return set().union(*(buyers[g] for g in a))
def amount_by_unit(d):
    sums=Counter()
    for g,v in d.items(): sums[G[g]['unit_name_zh']]+=v
    return '、'.join(f'{amt(q)} {u}' for u,q in sums.items())
def load_days(s):
    return min((Fraction(s['w'].get(g,0),q) for g,q in s['i'].items()),default=None)
def duration(t):
    if t is None: return '无商品投入'
    return str(t.numerator) if t.denominator==1 else f'{t.numerator//t.denominator} 又 {t.numerator%t.denominator}/{t.denominator}'
def shortage(D):
    missing=Counter()
    affected=set()
    for s in sites:
        for g,v in s['i'].items():
            diff=D*v-s['w'].get(g,0)
            if diff>0:
                missing[g]+=diff
                affected.add(s['key'])
    return len(affected),missing
def repl(s):
    k=s["recipe"]
    if k=='flour_mill': return {'coal','wheat'}
    if k in {'cotton_mill','wool_mill'}: return {'coal'}
    return set()
none={g for g in demand if not supply[g]}
low={g for g in demand if 0<supply[g]<demand[g]}
risk=none|low
day_count,day_missing=shortage(1)
fortnight_count,fortnight_missing=shortage(14)
seasonal={g for g in demand if routes[g].get('resource_ceiling')==0}
freight=groups['freight_network']
freight_q=sum(s['q'] for s in freight)
freight_coal=PM['freight_network']['inputs_milli']['coal']
wood_batch=replace_fuel(PM['cotton_mill']['inputs_milli']['coal'])
meal_fuel=replace_fuel(PM['flour_mill']['inputs_milli']['coal'])
electric='electricity_service'
electric_options={method['recipe'] for method in PM.values() if electric in method['inputs_milli']}
catalogue=Counter()
for s in sites:
    catalogue.update({g:qty*s['q'] for g,qty in goods(R[s['recipe']],'inputs').items()})
industries=[]
for k,rows in groups.items():
    ins=set(rows[0]['i'])
    if not ins: continue
    coverage=min(load_days(s) for s in rows)
    affected=sum(bool(set(s['i'])&risk) for s in rows)
    industries.append((coverage,-affected,-len(ins&none),-len(ins&risk),k))
industries.sort()
printed=[]
def p(text=''):printed.append(text)
def table(*cols):
    p('| '+' | '.join(cols)+' |')
    p('|'+'---|'*len(cols))
def row(*cells):p('| '+' | '.join(map(str,cells))+' |')
p('## 2　工厂原料链与登记厂风险前十')
p()
p(f'**逐厂覆盖 {len(sites)} 家。** 1900 年 1 月 1 日历史厂表有 {len(SL)} 个独立企业键、{len(set((s["name"],s["site_name"]) for s in sites))} 个企业与厂址组合，分属 {len(set(s["polity"] for s in sites))} 个政体、{len(set(s["district"] for s in sites))} 个行政区。与目标 629 家相差 {629-len(sites)} 家。该差数只表示未能逐户对应的范围。仓内没有这 629 家同次开局的名册、实际市场和首日可售库存，无法据此确定全体断链厂数或全体风险前十。')
p()
p('**动态增设边界。** 对有居民、人口池和登记区且未被历史厂占用的市场，棉纺、毛纺、面粉、榨油四选至多一条，再各选至多一条煤矿、铁矿、铜矿、棉场、锯木、焦化和水泥。每市 0–8 家，11 个候选配方不能全部相加。若有 E 个符合条件的市场，额外条目至多 8E。若差额全部来自该分支，至少要有 70 个符合条件的市场。该条件不能证明已增设 557 家。')
p()
p('可用工人数为总工时除以 8 后向下取整，预算为本地生产方现金的六分之一后向下取整。各线依次占用同一预算及劳工，受资源、住户篮、非本地库存和运期限制。小型加工线按整批的百分之一组织，采矿和种植须用整批。锯木、焦化、水泥不预买厂内原料。正式统计还可纳入工坊及建设登记厂。本节 Rust 路径相对 `rust/strategic-host/src/`。见 `formal_bootstrap/opening.rs:660–721`、`formal_enterprise/industry.rs:306–431`、`formal_enterprise/ventures.rs:35–52`、`formal_enterprise/settlement.rs:84–97`。')
p()
p('### 2.1　投入、备料与可替代性')
p()
p(f'每址一条启用工艺，按工艺 ID 等于厂表 recipe 取值。{sum(s["q"]==1 for s in sites)} 家日容量 1 批，{sum(s["q"]==2 for s in sites)} 家 2 批，合计 {sum(s["q"] for s in sites)} 批/日。{len(groups)} 种启用工艺均为每线每日 1 批，未计升级方案和安装设备。{sum(bool(s["i"]) for s in sites)} 家加工厂需 {len(demand)} 种商品，{sum(not s["i"] for s in sites)} 家初级厂初始工艺不耗商品。按工厂和原料配对共 {sum(len(s["i"]) for s in sites)} 项，其中 {sum(len(s["i"])-len(repl(s)) for s in sites)} 项固定，{sum(len(repl(s)) for s in sites)} 项允许有条件替换。')
p()
p(f'**满班一日用料**为 {amount_by_unit(demand)}。**厂内开局备料**为 {amount_by_unit(stock)}。日用量 = 启用工艺每批千分量 × 每线日批数 × 厂表日容量 ÷ 1,000。同品同单位累加。库存覆盖日数为各投入“本厂备料 ÷ 本厂满班日耗”的最小值，完整班组按整批约束。')
p()
p(f'原有生产线与商品目录共有两项用量差异。军械每批钢从目录 2 吨变为 3 吨，铁路设备从 12 吨变为 14 吨。12 家军械、7 家铁路设备合计每天多需钢 {amt(demand["steel"]-catalogue["steel"])} 吨。军械每厂备钢 28 吨，可供 9 整批，余 1 吨。铁路设备每厂备钢 168 吨，可供 12 批。见 `data/alpha/commodity_market_1900.json:1800–1847`、`data/alpha/tech_pm_1900_1925.json:967–1042`。')
p()
p(f'**替料不与原料叠加。** 5 家棉纺、3 家毛纺与 1 家面粉厂均备煤 14 日。厂内煤与替代燃料耗尽且本地煤不够时，按煤 {heat["coal"]:,}、原木 {heat["timber"]:,} 兆焦/吨等热量折算，外购量按千克向上取整。棉纺和毛纺每批 1 吨煤可换 {amt(wood_batch)} 吨原木。面粉厂每批 10 吨小麦产 7.8 吨面粉，剩余质量按 50% 回收得 1.1 吨，足以替代 0.4 吨煤所需的 {amt(meal_fuel)} 吨原木，余料供热不入库。面粉厂备小麦 14 日，用尽后可按供给和价格改用等质量黑麦、玉米或稻米。肉鱼择一的罐藏工艺未在 72 家中启用。矿井提升附加煤和机械取决于采深，浅层已采占比不超过 25% 时为零。')
p()
p(f'**电力按本地当班计。** {sum(s["recipe"] in electric_options for s in sites)} 家所属工艺组有耗电方案，含 {len(groups["arms_factory"])} 家军械厂对应的野炮订造工艺。该工艺复用精加工用料，见 `tech_pm/mod.rs:180–188`、`data/alpha/tech_pm_1900_1925.json:785–799`。备选工艺不代表已经解锁或投产。开局登记厂中用电厂 {len(buyers[electric])} 家、发电厂 {len(makers[electric])} 家，日耗和日产各为 0 兆瓦时。地区火电工序每批用煤 5 吨、水泥 0.05 吨，产电 6 兆瓦时。工厂发电结算后只在本地可用，国家汇总不另供电。用电不能从预付备料提取，也不能用跨区货运补足。清算时余电归零。见 `data/alpha/commodity_market_1900.json:775–788,1879–1898`、`formal_enterprise/industry.rs:231–233,267–271`、`formal_enterprise/market_production.rs:637–638,987–994`、`formal_macro.rs:446,869`、`formal_macro/local.rs:1778–1784,2116–2117`。')
p()
p('工艺依据为 `formal_bootstrap/opening.rs:611–616`、`formal_enterprise/production_methods.rs:75–117`、`formal_enterprise/industry.rs:63–89,136–143,163–184,498–580`、`tech_pm/state.rs:135–150`、`tech_pm/mod.rs:180–192,340–355`。替料见 `formal_enterprise/market_production.rs:204–244,275–324`、`formal_macro.rs:165–184,2335–2344`、`formal_macro/fuel_energy.rs:5–21`、`data/alpha/commodity_market_1900.json:6–9`。采深见 `formal_macro/resources.rs:692–704`、`mineral_lifecycle.rs:154–159`。')
p()
p('### 2.2　登记厂中上游缺料风险最高的 10 个行业')
p()
p('筛选总体为 72 家中有商品投入的 15 个行业。按行业内最短厂内备料日数升序，同值依次按涉及厂数、登记厂无供应者的投入种数、两类短缺合计种数降序，完全相同按配方 ID 排序。涉及厂数按企业键去重。两种缺口列互斥。“供不及用”仅指有生产者且满班总产能小于满班总日耗。排名反映备货紧迫程度及对登记厂以外渠道的依赖，不能判定实际停产。')
p()
table('位次','行业','涉及 / 行业家数','最短备料（日）','登记厂无供应者','登记厂供不及用','行业满班日耗')
for rank,(days,affected,_,_,k) in enumerate(industries[:10],1):
    rows=groups[k]
    d=sum((Counter(s['i']) for s in rows),Counter())
    row(rank,R[k]['name_zh'],f'{-affected} / {len(rows)}',duration(days),goodslist(none&set(d)),goodslist(low&set(d)),terms(d))
p()
p('未列入前十的加工行业为'+'、'.join(R[k]['name_zh'] for *_,k in industries[10:])+'。各原料单位见下表。')
p()
p('### 2.3　厂内备货与厂间供给')
p()
p(f'**最先需要市场补货的是 {day_count} 家货运企业。** 共 {freight_q} 批/日，钢和黄麻两种厂内备料均为零。每批需钢 0.024 吨、黄麻 0.060 吨，首日满班须另购钢 {day_missing["steel"]/1000:.3f} 吨和黄麻 {day_missing["jute"]/1000:.3f} 吨。14 家各缺两种材料，共 28 个厂料组合。每家开一批合计需钢 0.336 吨及黄麻 0.840 吨。各地须分别满足，全球数量充足也不能证明已送达。')
p()
p(f'货运每批提供 3,000 吨公里运力，耗煤 {amt(freight_coal)} 吨。满班日耗煤 {amt(freight_q*freight_coal)} 吨。厂内合计备煤 {amt(sum(s["w"]["coal"] for s in freight))} 吨。各厂可支撑 {freight[0]["w"]["coal"]//freight[0]["i"]["coal"]} 个整日的煤耗，仍缺钢和黄麻。见 `data/alpha/tech_pm_1900_1925.json:929–946`、`data/alpha/commodity_market_1900.json:1900–1936`。')
p()
p(f'以 14 天满班不补货比较，货运、军械、铁路设备合计 {fortnight_count} 家不足，钢分别差 5.040、168、196 吨，共 {fortnight_missing["steel"]/1000:.3f} 吨。黄麻差 {fortnight_missing["jute"]/1000:.3f} 吨。钢涉 33 家，黄麻涉 14 家且都属于前者。比较值按厂逐料取 max(0, 14 × 日用量 − 厂内备料) 再求和，未将其他工厂多出的煤转借或跨品抵扣。14 天为备料比较窗，与长期日产差额分列。')
p()
p(f'**开局季节约束。** 对照第 1 节的当日资源上限，{goodslist(seasonal)}当天新增上限为零，直接涉及 {len(identified(seasonal))} 家。14 家货运企业无黄麻备料，5 家棉纺厂有原棉 350 吨，1 家面粉厂有小麦 140 吨。登记厂的原棉 2 吨/日和小麦 40 吨/日为满班产能，开局当天不能按此计入新供给。面粉厂可换粮，但三种替代谷物也处于非收获期。见 `l0_seasons.rs:125–164`、`formal_macro/resources.rs:522–529,749–755,781–789`。')
p()
p('**上季库存仍可补货。** 新开局按市场汇总厂内备料。黄麻、原棉等上季收成先扣此前耗用和仓损，再受库存天数限制。扣除现货、短途在运、私储、救济及厂内已付材料后，正余额进入产地仓，尚未售出或送达。小麦等谷物另按零售、私储和救济分仓。见 `formal_bootstrap/opening.rs:335–345,726–739`、`formal_macro/local/seasonal.rs:95–104,131–197`、`formal_macro/resources.rs:544–609`。')
p()
p(f'**登记厂间供给。** {len(none)} 种原料在这 72 家中没有生产者，涉及 {len(identified(none))} 家。另 {len(low)} 种有生产者但满班日产不足，涉及 {len(identified(low))} 家。两组重合 {len(identified(none)&identified(low))} 家，去重后 {len(identified(risk))} 家。后者每日缺生铁 88 吨、钢材 53.160 吨、原棉 23 吨、机械 {amt(demand["machinery"]-supply["machinery"])} 标准机组。其余 {len(demand)-len(risk)} 种登记厂产能达到登记厂日耗，未扣居民、贸易及其他用户订单。')
p()
p('**全市场补货。** 25 种原料都有生产路径。先按同一商品汇总登记厂产能，未叠加未开工的备用工艺。表中“来源”标明市场工序或基础产出路径，不将路径当成已成交数量。工业化学品含炼油联产和化工厂产出。当地散装水泥免黄麻包装，该规则不免货运企业的黄麻。初级资源、地区作坊、动态增设工厂、市场库存和到货会改变可用量。见 `formal_macro/local.rs:570–596,633–712,1813–1816`。')
p()
p('**投料与停工。** 停工记录按当班配方逐料比较，厂内可用量加本地现货不足一批即列为缺料。同一厂可同时受订单、资金、利润、劳力和资源约束。对有资金和委托的加工厂，若常规投料不足一批，还可在资源、人工、现金等条件满足时直接采供一批。备料按目标库存天数摊减补货订单，不能将满班日耗等同于当天现货采购。见 `formal_enterprise/settlement.rs:281–330,389–419`、`formal_enterprise/market_production.rs:692–725,777–815,844–875,943–963`。')
p()
p('下表差额 = 登记厂满班日产 − 登记厂满班日耗，两者均按行首单位/日，厂内备料为时点量。商指 `data/alpha/commodity_market_1900.json`，地指 `rust/strategic-host/src/formal_macro/local.rs`，数字为行号。')
p()
table('原料（单位）','用料厂数','厂内备料','日耗','产出厂数','日产','日差额','市场工序与来源')
for g in sorted(demand,key=lambda g:(g not in none,g not in low,-len(buyers[g]),g)):
    paths='、'.join((R[r['id']]['name_zh'] if r['id'] in R else '基础产出')+'（'+r['loc']+'）' for r in routes[g]['routes'])
    row(f'{n(g)}（{G[g]["unit_name_zh"]}）',len(buyers[g]),amt(stock[g]),amt(demand[g]),len(makers[g]),amt(supply[g]),amt(supply[g]-demand[g]),paths)
p()
p('**链条传导。** 1 座高炉满产 16 吨生铁/日，9 家钢厂需要 104 吨/日。高炉本身还须每天取得焦炭 12 吨和石灰石 4 吨。钢厂直接再用焦炭 26 吨、石灰石 13 吨。9 家钢厂的 96.2 吨钢/日还取决于这些原料到厂。钢直接供应货运、军械、铁路设备和机械四类企业，涉及 38 家。机械又投入军械与铁路设备，铁路设备再供应货运。间接用钢未重复计入直接日耗。')
p()
p('### 2.4　逐厂索引')
p()
p(f'厂表行号指 `{sf}` 的 key，工艺行号指 `{pf}` 的原有生产线 ID。各原料按“满班日耗 / 厂内备料”列示，◆ 标出可有条件替换的原料。单位沿用上一表。最短日数仅按指定配方计算。6 家初级厂另受资源与人时约束。')
p()
p('<details><summary>展开 72 家逐厂明细</summary>')
p()
table('厂表行号','企业键 · 厂址','工艺 ID · 行号','批/日','原料（日耗 / 备料）','最短日数')
for s in sites:
    k=s['recipe']
    materials='、'.join(f'{"◆" if g in repl(s) else ""}{n(g)} {amt(q)} / {amt(s["w"].get(g,0))}' for g,q in s['i'].items()) or '无'
    row(SL[s['key']],f'`{s["key"]}` · {s["site_name"]}',f'`{k}` · {PL[k]}',s['q'],materials,duration(load_days(s)))
p()
p('</details>')
(out/'industry.md').write_text('\n'.join(printed)+'\n',encoding='utf-8')

