"""Compose the requested single report from the three static sections."""
from pathlib import Path
import json
work=Path(__file__).resolve().parent
def read(file):return (work/file).read_text(encoding='utf8').strip()
goods=json.loads(read('commodities.json'))
title=r"""# 1900 开局数学配平体检报告

**核算日为 1900 年 1 月 1 日。** 静态核算采用 §main 564f8674a§ 的新局数据、配方与规则。数值未混入历次日结或实机观测。

|范围|可核实结果|仍缺的数据|
|---|---|---|
|67 种商品|67 种均有生产路径。10 种当日新增量上限低于需求的 30%，其中 4 种有目录直需，6 种只有配方上游需求。四项直需在首次收获前与原始库存合差 16,836,630.52 吨。|首日各市场分仓后的净库存、订单与实产。表中按资源限额和产能分别列示。|
|629 家企业|历史厂表逐址列出 72 家。14 家货运企业满班首日需另购钢 0.360 吨、黄麻 0.900 吨。|另 557 家的同版开局名册，全部 629 家的实际配料与市场可购量。行业排名限 72 家。|
|货币与周转|流通现金 5,123,326,424,871 生丁。72 家厂的周转目标合计至少 14,842,680 生丁。|五类认股后账户余额、26 家商业银行认购明细及企业实拨款。无法计算各类期末占比和实际欠拨额。|
|剩余必补 Top 10|首次收获前 59 天有 9 项分仓前存量不足，按相对缺口率排序。第 10 项单列货运厂备料缺口。|分仓前差额不等于应追加的库存。实际补量要扣同一时点已持有、可调入或可替代的实物。|

**路径。** 根目录为 §D:\programs\WWO\wwo-population-foundation-v32§。以 §data/§、§rust/§ 开头的路径相对根目录。其余源码路径相对 §rust/strategic-host/src/§。冒号后为行号。人口版本 45，市场校准版本 4，见 §data/historical_population_1900/runtime-manifest.json:3–4§。"""
actions={
'wheat':'核算上季谷物净余和磨粉替料。1 家面粉厂另有小麦 140 吨。商 1209',
'oilseeds':'先核榨油所需原料，再核食用油、肥皂与食用脂用量。商 1305、1696、1949',
'raw_cotton':'核棉场上季余货和到站时间。5 家棉纺厂有 350 吨，满班每日需 25 吨。商 1591、2121',
'maize':'分开核蒸馏用粮与磨粉替代。此处只算原配方中的玉米。商 2079',
'tobacco':'核消费地烟草和产地未售量。另有雪茄上游用量，未加在本行直需内。商 2104',
'sugar':'先核成品库存。锅炉换燃料不能补当班鲜料。地 683–694、2432–2435，季 108–118、149–175',
'pulses':'扣清上季已食用和已认购量，再核可售豆类。季 149–175',
'potatoes':'核主食实物与可替代热量。扣除本期可动用的上季余货。季 149–175，地 1588–1606、1627–1710',
'jute':'14 家货运企业没有厂内黄麻，先核当地交割。当地水泥免包装会降低目录链需。商 1900，地 1813–1816'}

last=["""## 4　剩余必补 Top 10

按 **59 天相对缺口率** 从高到低排。日量 Q 在有直接需求时取 D，否则取 U。差额 = 59 × Q − I₀ − 59 × X。缺口率 = 差额 ÷ (59 × Q)。只列可确定 1、2 月上限且差额为正的项目。日量和开局工艺保持不变，按分仓前库存、无损耗、无替代计算。上游和终端同属一条链，各行不可相加。

共有九项正差额，1、2 月的 X 均为零。鲜奶独占上限超过目录需求，详见第 1.1 节。生丝虽在当日红标内，原始库存 925.20 吨已超过 59 天配方需求 756.34 吨，余 168.86 吨。缺少实付或实产记录的项目不按零供给排名。

商 = §data/alpha/commodity_market_1900.json§，地 = §rust/strategic-host/src/formal_macro/local.rs§，季 = §rust/strategic-host/src/formal_macro/local/seasonal.rs§。原始数量见 §data/alpha/historical_world_economy_1900/countries_compact.json:1§ 和 §rust/strategic-host/src/formal_macro.rs:439–452,2273–2295§。收获约束见 §rust/strategic-host/src/formal_macro/resources.rs:255–301,522–530,749–755§、§rust/strategic-host/src/l0_seasons.rs:125–169§。计算用未舍入数，列示值取至 0.01 吨。

|位次|商品与定义|口径|59 天日量合计 − I₀ − 59 天新增上限（吨）|差额（吨）|缺口率|需要补齐的来源与受影响环节|
|---:|---|---|---:|---:|---:|---|"""]
ranked=[]
for i,g in goods.items():
    if g['coverage_upper'] is None or g['coverage_upper']>=1:continue
    demand=(g['base_demand'] or g['gross_demand'])*59
    stock=g['opening_inventory']
    supply=g['resource_ceiling']*59
    delta=demand-stock-supply
    if delta>0:ranked.append((delta/demand,i,demand,stock,supply,delta))
for n,(pct,i,d,stock,supply,delta) in enumerate(sorted(ranked,reverse=True),1):
    g=goods[i]
    last.append(f"|{n}|{g['name']} 商 {g['source_line']}|{g['coverage_basis']}|{d:,.2f} − {stock:,.2f} − {supply:,.2f}|{delta:,.2f}|{pct:.4%}|{actions[i]}|")
last.append("""
**第 10 项单列货运厂开班备料，不与上表排序。** 14 家货运厂每日共 15 批，首日厂内钢材缺 15 × 0.024 − 0 = 0.360 吨，黄麻缺 15 × 0.060 − 0 = 0.900 吨。当地可购量与交付时间决定能否开班。见商 1900，§data/world_map/historical/industrial_enterprises_1900.json§ 逐厂行号见第 2 节。区域市场货源和厂内材料不能直接相加。按 14 天登记满班用料，33 家厂合差 369.040 吨钢、12.600 吨黄麻，见第 2.3 节。货币总量不能代替各户可用现金。缺少认股后的净余额时，不把周转目标列作欠拨额。两类结果与 59 天商品差额分开。

### 同版开局需补齐的字段

所有记录需使用同一世界、同一开局版本，带日期和结算环节。用市场、政区、企业、账户和商品标识关联。开局认股结束时的存量和首日结算完成后的流量分开记录。

|缺项|所需字段|据此可算|
|---|---|---|
|分仓和订单|人口池与市场对应、当地消费篮、货架、公储、私储、产地余货、厂内已认购量、在途与损耗、替代品、居民与企业净订单|实际日需、开局可售库存与短缺分布|
|日供给|市场、商品、产地、工厂或作坊、启用工艺、实际批数、联产分配、实产、自用、调入调出、交付量|新增产量与可售量分开核算，按当日真实需求计算低于 30% 的商品|
|629 家厂|逐厂企业键、厂址、实际市场、所有者、产线与工艺、日容量、备料、采购占用、可用工时、各料可购量、运期、委托与停产原因|补齐 557 家未对应记录，按同一时点的原料可得量计算全部行业断链数和排名|
|资金与周转|账户角色、持有人、辖区、净现金、冻结款、派生存款负债、企业与财政共用账户、发行前基础币、业主认缴、银行认购、补拨、批次工资与材料单价|居民、国库、商业银行、企业、批发商五类占比，26 家银行实收，企业可覆盖日数及欠拨额|
""")
first=read('goods.md').replace('household_demand_1900.json§','household_demand_1900.json:40–80§').replace('household_demand_1900.json'+chr(96),'household_demand_1900.json:40–80'+chr(96))
money=read('money.md').replace('### 开局货币与周转金','## 3　开局货币与周转金',1)
report='\n\n'.join((title,first,read('industry.md'),money,'\n'.join(last))).replace('§',chr(96))
target=work.parent/'1900_opening_balance_audit.md'
backup=work/'1900_opening_balance_audit.original.md'
if not backup.exists() and target.exists():backup.write_bytes(target.read_bytes())
target.write_text(report,encoding='utf8')
print(target)
