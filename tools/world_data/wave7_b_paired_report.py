import csv
import math
import re
import sys
from datetime import date
from pathlib import Path

def read(path):
    with path.open(encoding="utf-8", newline="") as src:
        data = list(csv.DictReader(src))
    assert len(data) == 121 and data[0]["date"] == "1900-01-01" and data[-1]["date"] == "1910-01-01"
    assert all(int(z["day"]) == (date.fromisoformat(z["date"]) - date(1900,1,1)).days for z in data)
    assert sum(int(z["interval_days"]) for z in data) == 3652
    assert all(z["ledger_cash"] == z["ledger_budget"] and z["seed"] == "0" for z in data)
    return data

def value(r, k):
    return float(r[k]) if r.get(k) else 0.

def aggregate(rows, k):
    return sum(value(r,k) for r in rows)

def annual(rows, year):
    return [r for p, r in zip(rows, rows[1:]) if p["date"][:4] == str(year)]

def change(a,b):
    return (b / a - 1) * 100 if a else float("nan")

def growth(rows,k):
    return change(value(rows[0],k),value(rows[-1],k))

def summary(rows):
    for year in range(1900, 1910):
        yr = annual(rows,year)
        start = rows[(year-1900)*12]
        end = yr[-1]
        days = aggregate(yr, "interval_days")
        print("YEAR", year, "annual_pop%", round(change(value(start,"population_world"),value(end,"population_world")),3),
              "freight/day", round(aggregate(yr,"intercontinental_dispatches")/days,2),
              "productive_plants/day", round(aggregate(yr,"interval_plant_days")/days,2),
              "industrial_batches",int(value(end,"industry_batches")-value(start,"industry_batches")),
              "new_credit",int(value(end,"loans_disbursed")-value(start,"loans_disbursed")),
              "repaid",int(value(end,"loans_repaid")-value(start,"loans_repaid")),
              "months_with_outstanding",sum(value(r,"loan_principal")>0 for r in yr),
              "ms/day",round(aggregate(yr,"step_ms")/days,2),"entities",end["entities"],"rss_KiB",end.get("rss_kib",""))
    for k in ["world","asia","europe","africa","north_america","south_america","oceania"]:
        col="population_"+k
        print("POP",k,rows[0][col],rows[-1][col],round(growth(rows,col),3))
    for k in ["banks","bank_reserves","bank_required_reserve","bank_deposits","loan_contracts","loans_disbursed","loans_repaid","loan_principal",
              "overdue_principal","bankruptcies","famine_deaths","in_transit","max_delivery_days","ledger_cash","ledger_budget","funded_governments",
              "defaulted_governments","unrest_bp","war_exhaustion_bp","construction_parcels","construction_projects","plants_operating","firms_live","interval_operating_sites","population_journal_events"]:
        print("END",k,rows[-1].get(k,"unavailable"))

if len(sys.argv) == 2:
    summary(read(Path(sys.argv[1])))
    sys.exit()

out, before_log_id, rich_id, after_id = Path(sys.argv[1]), *sys.argv[2:5]
b=read(out/"wave7_b_before.csv")
extra=read(out/"wave7_b_before_observations.csv")
a=read(out/"wave7_b_after.csv")
for i,(initial,expanded) in enumerate(zip(b,extra)):
    changed=[k for k in initial if k not in {"rss_kib","step_ms"} and initial[k]!=expanded.get(k)]
    if changed: raise ValueError(f"Raw observer changed original economic history at row {i}, {changed}")
assert all(int(r["districts"])==8713 for r in a+b)
daily=[int(v) for r in a[1:] for v in r["daily_intercontinental_dispatches"].split("|")]
assert len(daily)==3652 and sum(daily)==aggregate(a,"intercontinental_dispatches")
summary(extra);summary(a)
def count(v):return f"{int(v):,}"
def dec(v):return f"{v:,.2f}"
def percent(v):return f"{v:+.2f}%"
def end(rows,k):return value(rows[-1],k)
def duration(k):
    s=(out/f"wave7_b_{k}.log").read_text()
    return (float(re.search(r"completed 3652 days, seed 0, wall ([\d.]+)s",s)[1]),
            int(re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)",s)[1])/1024,
            re.search(r"Elapsed \(wall clock\) time \(h:mm:ss or m:ss\):\s*(\S+)",s)[1])
lines=[]
def title(t):lines.extend(["","## "+t,""])
def table(cols):lines.extend(["| "+" | ".join(cols)+" |","|"+"|".join("---" for _ in cols)+"|"])
def row(*vals):lines.append("| "+" | ".join(map(str,vals))+" |")
def rates(rows,k):
    v=[100*value(r,"price_"+k)/value(rows[0],"price_"+k) for r in rows];return f"{min(v):.1f}–{max(v):.1f}",f"{v[-1]:.1f}"
baseurl="https://github.com/ryoumiyahayato/wwo/actions/runs/"
lines+=["# WWO 第 7 波 7-B · 1900—1910 十年后端推演",
"","从 1900-01-01 出发，逐日推进正式游戏时钟到 1910-01-01。两组均为种子 0、3,652 天、121 个自然月边界快照，使用相同的正式 1900 年行政区和 R14 城市建设数据。开局有 53 个主权国家、8,713 个二级政区，建设包含 300 座城市的 600 块工业和军事预留地。AI 可用的候选地块另计。",
"",f"[首次未调平实跑]({baseurl}{before_log_id}) · [原始经济逐日观测复跑]({baseurl}{rich_id}) · [调平后实跑]({baseurl}{after_id})",
"","首次 CSV 和计时保持原样。共同的地图装配把海岸栅格漏掉的伊斯坦布尔按正式历史行政区标识绑定到区治；原始版与调平版使用同一地理输入。另一次相同原始经济的推演补录饥荒死亡、实际开工厂日、贷款流水等指标。两份基线 CSV 中 121 个时点的原有经济字段逐项一致。人口按不重叠的居住根账户汇总，英国为不列颠群岛，俄国归欧洲，奥斯曼归亚洲。"]
title("病灶与改动")
table(["首次及中间推演暴露的病灶","实际结算改动"])
row("农村劳力、资源区和城市市场错位，粮仓与居民断开","把有普查定位的劳力与其实际地块归入同一市场。未定位地块按本国人口、已有腹地和空间归属分配。自用收成消耗剩余耕地和工时，按热量替代缺口。")
row("粮食与其他生活资料共同压低生育时重复计入食物不足","生产年龄妇女人均年生育基准由 0.14 调为 0.16。保留营养对生育的直接作用，其他生活条件的权重为 15%。饥荒死亡对缺口呈立方响应，完全断粮时的最高额外死亡强度保持原值。")
row("大宗货物第一程能出发，后续换乘可以排到数年以后","真实运力、运费、实物库存照常约束订单。按正常路线时长和 14 日等候窗口拒绝无法合理衔接的新增货单。")
row("有跨洲实货运到，承运服务却没有已付费的最终买家","按已完成货单实际运费的 65% 作为承运经营费预算，购买现有运力服务。未成交余额留在运输账户。")
row("棉纺、冶炼企业耗尽开局原料；背景加工厂先吃掉次日已排单的投入","区域大宗物料可以通过国内有偿线路流动。给已获资金但未交齐的原料单预留库存；企业、银行和实际生产采用同一市场。")
row("机器无人购买时上游生铁接近价格底部；首次维修校准反过来迅速买空机器","企业维护预算来自上期销售额的 2%。实际购买另外受当日机器供给和仓库周转期约束，保留资金、实货和扩产竞争。")
row("有准备金却没有真实放款；整月投入订单超过单笔贷款上限","按 28 日采购周期保留工资和其他物料资金，以市价核算可交割批量，在准备金、单户集中度和抵押上限内申请贷款。用现存材料交割，计息、还款和破产沿用正式命令。")
row("早年在途订单堆积；支付和人口账簿重复保存相同字符串","缩短不可执行的预约队列，支付采用紧凑回执表示。人口账簿共享重复居住区与队列标识，同时保留每笔日期、数量、回放顺序和旧存档格式。")
if set(sys.argv[5:]) & {"--capital-freight","--plant-freight"}:
    row("铁路运力和电力可从开局一直囤到多年后；有资金却无法从别的国内货站买到一台机器","零库存期服务按班次失效。实际质量和运费允许有库存的国内供应商交付资本货物，既有跨国散货规则保持其原有适用范围。")
    row("旧报价把同一批缺货同时作为库存压力和未交订单，两项都加价 55%","库存与未交订单的价格响应分别为 0.33 和 0.20，实际报价继续随库存、订单和加工投入更新。")
if "--plant-freight" in sys.argv[5:]:
    row("有资金和真实订单的纺织厂因居民煤价无法覆盖运费而缺一班原煤","生产企业将未来 14 天有订单的投入量按加工毛利出价，最多使用该毛利的一半支持运费。市场照付货价与运费并预订真实舱位。仓库为下一班已经有资金的投入保留部分刚到货的非主食原料。")
    row("运输服务计入始发地，收货地无对应订单；有到货日和开工日错开","始发和收货地按同一笔实收运费分配经营预算。班次按已订运输预测需求，到货后按当天实际运力服务付款。")
    row("有一个班次的实物仍不能复工；有银行、有企业闲钱但整整十年没有存款","以单班库存检验复工，扩产另检完整新增能力。企业留足工资和投入，将有盈利支持的富余资金部分存入本国银行，短缺时先经正式提款程序取回自有存款。")
    row("自用粮曾按全体人口缺粮量乘农户比例估计，掩盖五个阶层的购买力差异","用农户与未分类住户实际购物后的未满足主食热量计算自用需求，仍受剩余工时、地块和产量制约。")
    if "--quarry-calibration" in sys.argv[5:]:
        row("多个钢厂在第四年仍只有开局批次。原始登记表中全世界只有英国一处石灰石采场","在有来源的六个已开采矿区增加采掘能力。使用正式地图多边形核对美国科普莱、德国多尔纳普、法国勒泰伊、湖北大冶、日本葛生和俄国波多利斯克。各区开局产量为零，单区每日 250 或 500 吨是情景能力上限，开采仍须投入本地劳力。")
        row("有利润的工厂缺单项原料，采购还要求买方为同一笔货价重复提供地方及国家流动资金","只用实际短缺的投入分摊运费出价。地方批发商实付货款，国内清算另付运费及关税。登记工厂可以按真实货价与运费跨境购买已有区域货物。")
        row("盈利企业把闲资存入银行，有能力自购原料时却跳过备料","自有营运资金与贷款均可购买已存在的原料。缺少配套交货时，企业只可自担一班的库存风险。银行仍须核验配套供给、抵押品及偿付能力。")
        row("罗萨里奥普查市场有逾百万居民，却未分到地块。中度缺粮线性压低生育","仅为没有普查归属的地块补选最近的有人口中心，按实际耕地面积分配农田。生育仍在断粮时降至零，在中等营养下用 0.5 的缓冲系数调节。")
        row("长期账簿反复持有同一货币、账户、付款类型及批次的 JSON","共享重复词条。连续付款批次记录其交易区间、日期和解押金额，保留每笔明细及旧存档的字段顺序。")
    lines+=["","调平前保留开工时的 main（a94ade8）。本轮调平后包含随任务进行合入 main 的 #386 世界电讯报（6a7ffca），加计其正常订阅和归档开销。"]
if "--supplier-bids" in sys.argv:
    row("采购方负担得起运费，零现货的地方采场与加工厂仍收不到订单","将可支付的订单传给有矿层或具备原料且可盈利开工的供应商。发运仍须实际生产、成交并取得运力。")
if "--funded-prices" in sys.argv:
    row("已经用自种粮、救济解决的膳食与无现金的需求同时推高批发报价","居民的实际营养缺口全部保留。报价的备货目标按实际成交量与未花现金能支付的短缺单计算，同一阶层的储蓄只分配一次。")
if "--stock-parts" in sys.argv:
    row("企业有盈利与足额抵押品，缺一部分实物时仍无法为小批到货融资","最近三个采购周期净经营收入为正的老厂可以分批购买现有投入。配套交付未确认时，单班采购获贷额度折半，并按实际拿到的物料份额检查还款覆盖。")
if "--retail-stock" in sys.argv:
    row("跨市分店要求满一个批发单位。对按吨计量的小市场，已存在的可售商品不足一吨也被排除","用开门首小时的需求估算最小备货量，大市场仍采用一个批发单位。至少达到一个可交易毫单位及一分货款，同时检查地块、经营资金与当地短缺。")
    row("受限运输条件下，当日可供量的溢价被多日补库目标摊薄","按当日可交割数量占当日需求的比例计入报价。货运、仓储补库目标和现金结算分别记录。")
if "--rural-shifts" in sys.argv:
    row("有农地和闲置劳力的市场中，工资家庭缺钱购粮，原有自留粮模型仅覆盖小农","工资家庭按当地已在耕作的农户比例获得临时农作的机会，动用剩余劳时和实际地块，以收获实物抵充自己尚未购买的口粮。")
if "--idle-payroll" in sys.argv:
    row("登记企业有真实员工却在停工当天不承担维持费用","仍在经营且曾雇工的厂以此前实际岗位的八分之一为留守上限。企业支付现有现金，工资进入当地工资账户，占用实际劳时，停工当天的工业批次仍为零。")
title("终点宏观快照")
table(["指标","未调平","调平后"])
for k,name in [("population_world","全球人口"),("famine_deaths","累计饥荒死亡"),("funded_governments","现金为正的主权国"),("defaulted_governments","违约主权国"),("firms_live","存活工业企业"),("plants_operating","终点当天实际开工厂数"),("interval_operating_sites","最后一个月实际开工的不同厂数"),("industry_batches","十年工业批次"),("banks","商业银行"),("bank_reserves","银行现金准备金"),("bank_deposits","银行存款负债"),("loan_contracts","累计贷款合同"),("loans_disbursed","累计放款本金"),("loans_repaid","累计偿还本金"),("loans_written_off","累计核销本金"),("loan_principal","未偿贷款本金"),("bankruptcies","累计企业破产案件"),("in_transit","在途货批"),("max_delivery_days","在途货批最长计划运输日数"),("ledger_cash","正式账本余额合计"),("ledger_budget","对应账本预算")]:
    row(name,count(end(extra,k)),count(end(a,k)))
for k, label in [("unrest_bp","二级政区平均动荡"),("war_exhaustion_bp","主权国平均战争疲惫")]:
    row(label,*[dec(end(s,k)/100)+"%" for s in [extra,a]])
row("终点不良率",*[(dec(100*end(s,"overdue_principal")/end(s,"loan_principal"))+"%" if end(s,"loan_principal") else "无未偿贷款，未定义") for s in [extra,a]])
row("十年日均跨洲发运批数",*[dec(aggregate(s,"intercontinental_dispatches")/3652) for s in [b,a]])
for title_,ix,fmt in [("循环墙钟（秒）",0,dec),("进程峰值 RSS（MiB）",1,dec),("进程总墙钟",2,str)]:
    row(title_,*[fmt(duration(k)[ix]) for k in ["before","after"]])
row("平均每日结算与校验（毫秒）",*[dec(aggregate(s,"step_ms")/3652) for s in [b,a]])
title("跨期验收读数")
table(["按月及逐日检验","未调平","调平后"])
for seq,k,name in [(lambda s:s[1:],"funded_governments","120 个月末中现金为正的最少国家数"),
    (lambda s:[r for r in s if "1901-01-01" <= r["date"] <= "1903-12-31"],"funded_governments","1901–1903 年财政有现金的最少国家数"),
    (lambda s:s[1:],"interval_operating_sites","任何一个月内有实际产出的最少不同工厂数")]:
    row(name,*[count(min(value(r,k) for r in seq(s))) for s in [extra,a]])
row("120 个月中全月无工业批次的月数",*[sum(value(r,"interval_plant_days")==0 for r in s[1:]) for s in [extra,a]])
row("月末账本余额差额最大绝对值",*[count(max(abs(value(r,"ledger_cash")-value(r,"ledger_budget")) for r in s)) for s in [extra,a]])
row("有贷款月份中最高期末 NPL",*[(dec(max(rs))+"%" if (rs:=[100*value(r,"overdue_principal")/value(r,"loan_principal") for r in s if value(r,"loan_principal")]) else "无未偿月份") for s in [extra,a]])
row("同期现金准备金覆盖法定准备金的最小盈余",*[count(min(value(r,"bank_reserves")-value(r,"bank_required_reserve") for r in s[1:])) for s in [extra,a]])
for k,label in [("wheat","小麦"),("coal","煤"),("pig_iron","生铁"),("cotton_cloth","棉布")]:
    row(label+"全图所有市场报价相同的月数",*[sum(value(r,"price_min_"+k)==value(r,"price_max_"+k) for r in s[1:]) for s in [extra,a]])
def longest_zero(values):
    longest = current = 0
    for value_ in values:
        current = current + 1 if value_ == 0 else 0
        longest = max(longest, current)
    return longest
row("连续没有新增贷款的最长月数",*[longest_zero([value(r,"loans_disbursed")-value(p,"loans_disbursed") for p,r in zip(s,s[1:])]) for s in [extra,a]])
row("末年日均实际开工厂数",*[dec(aggregate(annual(s,1909),"interval_plant_days")/365) for s in [extra,a]])
row("末年日均实际开工占存活厂数",*[dec(100*aggregate(annual(s,1909),"interval_plant_days")/sum(value(r,"interval_days")*value(r,"firms_live") for r in annual(s,1909)))+"%" for s in [extra,a]])
if "physical_output_pig_iron" in a[-1]:
    lines+=["","下列为终点当天各市场实际完成的实物产量，包含登记工厂与其他加工单位。"]
    table(["1910-01-01 产品","实物单位/日"])
    for k,n in [("pig_iron","生铁"),("steel","钢"),("cotton_cloth","棉布"),("machinery","机器")]:
        row(n,dec(end(a,"physical_output_"+k)))
if "--quarry-calibration" in sys.argv[5:]:
    lines += ["", "采场来源与参照物均记录在 district_resources_1900.json 的对应条目。开局仍采用当时可用产能。"]
    lines += ["", "[湖北省文化和旅游厅 · 大冶石灰石及汉阳铁厂运输](https://wlt.hubei.gov.cn/bmdt/ztzl/zshb/201912/t20191226_1799389.shtml) · [下贝尔吉施博物馆 · 多尔纳普石灰厂](https://www.niederbergisches-museum.de/dauerausstellungen/oertlichen-kalkgewinnung/) · [正式多边形归属检查](https://github.com/ryoumiyahayato/wwo/actions/runs/46355409403)"]
title("世界与六洲人口")
table(["居住根账户","1900 开局","1910 未调平","十年变化","1910 调平后","十年变化"])
for key,label in [("world","全球"),("asia","亚洲"),("europe","欧洲"),("africa","非洲"),("north_america","北美洲"),("south_america","南美洲"),("oceania","大洋洲")]:
    k="population_"+key;row(label,count(value(a[0],k)),count(end(b,k)),percent(growth(b,k)),count(end(a,k)),percent(growth(a,k)))
lines+=["","1900 年开局人口来自游戏中有账的居住根账户。联合国人口司对历史世界人口的估计为 1900 年约 16.5 亿、1910 年约 17.5 亿，十年约 +6.1%。游戏覆盖与估计不同，绝对人数单独列示。[联合国《The World at Six Billion》表 1](https://www.un.org/development/desa/pd/sites/www.un.org.development.desa.pd/files/files/documents/2020/Jan/un_1999_6billion.pdf)"]
title("六洲逐年人口变化")
table(["区间", "亚洲", "欧洲", "非洲", "北美洲", "南美洲", "大洋洲"])
for y in range(1900,1910):
    start = a[(y-1900)*12]
    endyear = annual(a,y)[-1]
    row(f"{y}—{y+1}",*[percent(change(value(start,"population_"+k),value(endyear,"population_"+k))) for k in ["asia","europe","africa","north_america","south_america","oceania"]])
title("七国人口及财政")
table(["主权国","1910 人口","人口十年变化","国库现金","未偿债券本金","债务 / 现金"])
for k,label in [("british_isles_1900","英国"),("country_fra","法国"),("german_empire","德国"),("russian_empire","俄国"),("qing_empire","清朝"),("empire_of_japan","日本"),("united_states_1900","美国")]:
    c=end(a,"cash_"+k);d=end(a,"bond_debt_"+k);row(label,count(end(a,"population_"+k)),percent(growth(a,"population_"+k)),count(c),count(d),dec(100*d/c)+"%" if c else "无分母")
title("商品价格指数")
table(["商品","未调平月度范围","未调平终点","调平后月度范围","调平后终点","调平终点各市场最低—最高价"])
for k,label in [("wheat","小麦"),("coal","煤"),("pig_iron","生铁"),("cotton_cloth","棉布")]:
    row(label,*rates(b,k),*rates(a,k),count(end(a,"price_min_"+k))+"—"+count(end(a,"price_max_"+k)))
lines+=["","全国市场等权均价以开局为 100。模拟报价、指数和历史批发物价序列使用不同计量口径。货币金额均为游戏最小单位。"]
lines += ["","美国劳工部同时期的燃料与照明批发指数可作为数量级参照。1900 年 1 月为 122.6，1903 年 1 月升至 178.6，1910 年 1 月为 131.1。该组含多种燃料及照明用品，地域限于美国。跨国煤价的量化拟合须另备同口径的报价。[美国劳工部第 87 号公报，燃料与照明表](https://fraser.stlouisfed.org/files/docs/publications/bls/bls_v20_0087_1910.pdf)"]
title("逐年耗时、开工、贸易和信贷")
table(["年","未调平 ms/日","调平后 ms/日","年末活动实体","年末 RSS（MiB）","跨洲货批/日","实际开工厂/日","年度新放款本金","有未偿贷款的月末数"])
for y in range(1900,1910):
    yr,old=annual(a,y),annual(b,y);days=aggregate(yr,"interval_days");last=yr[-1]
    row(y,dec(aggregate(old,"step_ms")/days),dec(aggregate(yr,"step_ms")/days),count(value(last,"entities")),dec(value(last,"rss_kib")/1024),dec(aggregate(yr,"intercontinental_dispatches")/days),dec(aggregate(yr,"interval_plant_days")/days),count(value(last,"loans_disbursed")-value(a[(y-1900)*12],"loans_disbursed")),sum(value(r,"loan_principal")>0 for r in yr))
lines+=["","单日计时覆盖正式日推进和守恒校验。活动实体计数包括人物、市场、工业站点、军队、银行、未结贷款及在途货批。累计历史另存，RSS 会包括这些已提交记录。没有未偿贷款时，NPL 无分母。正式账本预算包含有储备支持的兑换；报告核对每个结算日的账户余额合计与当日预算。",
"","图中给出逐日跨洲实货发运，并叠加自然月日均值。企业开工以实际完成工业批次为准。存活与停工分别计数。可以在已装有正式地图和城市数据的仓库中复现。",
"","~~~bash","CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo run --locked --release --no-default-features --manifest-path rust/strategic-host/Cargo.toml --bin wwo-headless-sim -- --years 10 --seed 0 --export-csv local-artifacts/world-data-audit/wave7/wave7_b_after.csv","python tools/world_data/plot_wave7_b.py --directory local-artifacts/world-data-audit/wave7","~~~"]
(out/"wave7_b_decade_audit.md").write_text("\n".join(lines)+"\n",encoding="utf-8")
