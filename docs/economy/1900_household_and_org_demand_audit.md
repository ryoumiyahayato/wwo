# 1900 年居民、企业与组织商品需求审计

基点 98b6d2bb。人口开局 v45。[逐政体、逐商品和地区明细](1900_household_and_org_demand_audit.json)可按原始 ID 查询。

- 67 种商品中，38 种进入地区原始篮子，2 种仅作替代，27 种没有居民自动需求。按人口加权，生存篮子取整前为 **0.104424 分/人/日**。
- 151 个经济单位合计 604 个非空阶层账户。开局现金不足以支付一天生存需求的账户数，取整前为 0，取整后为 0。未分类没有人口。小账户部分商品日需求取整后消失。
- 工厂补料、盈利后的维护、机械扩产、财政购粮和军队采购可扣库。施工缺用料约束，货运只间接拉动燃料。社会组织基金缺商品订单。

## 1. 口径与适用范围

政治名册和经济表的 151 个 ID 一致。148 个在开局日有效，55 个符合独立或交战政权登记条件。当日不在有效期内的 cshapes_gw_5518, cshapes_gw_5519, cshapes_gw_552 仍计入经济表。政府地理记录不保证已开国库或已有余额。

[formal_bootstrap/historical_places.rs:74](../../rust/strategic-host/src/formal_bootstrap/historical_places.rs#L74)、[formal_bootstrap/opening.rs:867](../../rust/strategic-host/src/formal_bootstrap/opening.rs#L867)、[formal_organization_registration/territory.rs:89](../../rust/strategic-host/src/formal_organization_registration/territory.rs#L89)、[formal_ledger.rs:591](../../rust/strategic-host/src/formal_ledger.rs#L591)

沿开局继承链读取 1,593 个非空人口池，共 1,595,074,246 人。按正式分区重配人口、年龄和阶层。本次静态核算按经济单位合并池，未创建玩家和其他具名人物，未扣托管人口、迁移预留、救济或替代。宿主按本地市场合并，另按背景人口和可用比例缩放。两者的账户取整、成交和缺货可以不同。230 个市场和 422 家厂为任务给定的运行规模，本次未运行宿主复核。

[formal_population/opening.rs:79](../../rust/strategic-host/src/formal_population/opening.rs#L79)、[formal_population/demography.rs:337](../../rust/strategic-host/src/formal_population/demography.rs#L337)、[formal_population/social.rs:284](../../rust/strategic-host/src/formal_population/social.rs#L284)、[formal_bootstrap/administration/markets.rs:408](../../rust/strategic-host/src/formal_bootstrap/administration/markets.rs#L408)、[formal_bootstrap/economic_population.rs:5](../../rust/strategic-host/src/formal_bootstrap/economic_population.rs#L5)

## 2. 账户、购买顺序与负担能力

市场结算设五个账户，没有独立贫民标签。已匹配的职业身份优先，余数按下表城乡权重累计分配。前四项各合计 100%，未分类承接残差。各类在同一市场共享人均原始篮子，生存系数均为 1。

| 账户 | 乡/城占比 % | 工资/经营盈余权重 | 普通与富裕偏好 | 富裕门槛 | 储备天 | 展示普通/改善 |
|---|---|---|---|---|---|---|
| 体力与服务工人 (manual) | 38/62 | 1/0.18 | 0.81 | 40% | 3 | 0.81/0.23 |
| 小农与自营者 (smallholder) | 50.5/15 | 0.85/1.8 | 0.9 | 30% | 3 | 0.9/0.4 |
| 受薪与专业人员 (salaried) | 10/19 | 1.8/0.55 | 1.2 | 20% | 2 | 1.2/1.52 |
| 业主与食利者 (proprietor) | 1.5/4 | 1.5/7 | 1.52 | 15% | 2 | 1.52/3.8 |
| 未分类 (unclassified) | 0/0 | 1/1 | 1.0 | 30% | 3 | 1/1 |

展示初值来自 household_class_factor。已有结算时展示会先除去该系数再套最近市场缩放。正式日结不叠乘展示初值。人口查询会按重劳动比例增加主粮、按部分宗教占比调整食物。可选 ConsumptionPreferences 支持文化、宗教、阶层标签。日结 market_household_inputs 传入 (1, 0)，未调用该偏好接口。

[formal_population/households.rs:85](../../rust/strategic-host/src/formal_population/households.rs#L85)、[formal_population/households.rs:124](../../rust/strategic-host/src/formal_population/households.rs#L124)、[formal_population/households.rs:347](../../rust/strategic-host/src/formal_population/households.rs#L347)、[formal_population/needs.rs:54](../../rust/strategic-host/src/formal_population/needs.rs#L54)、[formal_population/profiles.rs:137](../../rust/strategic-host/src/formal_population/profiles.rs#L137)

具名人物另走个人生计结算。先吃自有或家庭共享存粮。玩家缺口留给本人决定，其他具名人物可先向当地企业购餐，再按个人钱包和现货报价买粮。候选为黑麦、玉米、稻米、马铃薯、豆类、面包、罐藏与腌制食品。此路径不套用五账户的成衣和燃料需求。

[formal_step.rs:185](../../rust/strategic-host/src/formal_step.rs#L185)、[formal_livelihood.rs:363](../../rust/strategic-host/src/formal_livelihood.rs#L363)、[formal_livelihood.rs:473](../../rust/strategic-host/src/formal_livelihood.rs#L473)

### 从需求量到有资金的订单

1. 先扣救济。缺粮按可得热量替代，缺煤按 1 份煤换 2 份原木。阶层现金不足时再按单位热量成本换便宜食物。
2. 以 B 表示生存账单，C 为扣预留后的现金，I 为已计入现金的当日收入。生存逐品先把数量向下取整至 0.001 目录单位，再把账单向上取整到分。可支配额为 E + floor((max(C−B,0)−E)/7)，其中 E=max(min(I,C)−B,0)。
3. 以 m 表示可支配额/B，p 为偏好。普通系数约为 4mp/(1+m)。富裕系数约为 min(16, max(m−门槛,0)×p) × min(1, max(C−max(I,B),0)/(B×储备天))。生存未买齐时跳过富裕层。B 或 C 为零时两层均为零。
4. 实际按万分点逐步截断。普通、富裕分别除以 max(0.5, 1+弹性×(现价/基价−1))，弹性为 0.65 和 1.2。先按可供热量的生存品、再按其余生存品、普通品、富裕品清算。按钱包和货架限额分配，成交才扣钱扣库。未满足的生存需求可以没有资金，普通和富裕品按已购和有资金的待成交量指导下一班生产。生存品仍可按实物需求安排自给生产。

[formal_macro/local.rs:627](../../rust/strategic-host/src/formal_macro/local.rs#L627)、[formal_macro/local.rs:664](../../rust/strategic-host/src/formal_macro/local.rs#L664)、[formal_macro/local.rs:1077](../../rust/strategic-host/src/formal_macro/local.rs#L1077)、[formal_household/demand.rs:52](../../rust/strategic-host/src/formal_household/demand.rs#L52)、[formal_household/demand.rs:117](../../rust/strategic-host/src/formal_household/demand.rs#L117)

### 每人每日基价成本与收入门槛

金额均为分。生存篮子含六种地区主粮、豆类、植物油、盐、普通成衣和煤。肉、奶、鞋、棉布和煤油属于普通品。非商品木柴和蔬菜无目录报价，未计价。取整前按物理量计价，账单列按政体和账户逐品取整后除以该类总人数。全球各类均值差异来自人口分布和取整。

| 账户 | 人数 | 取整前 | 生存账单 | 纯工资门槛 | 纯盈余门槛 | 现金不足单位 | 富裕系数为零单位 |
|---|---|---|---|---|---|---|---|
| 体力与服务工人 | 617,482,037 | 0.105118 | 0.105119 | 0.106682 | 0.654490 | 0/151 | 151/151 |
| 小农与自营者 | 792,180,448 | 0.103812 | 0.103813 | 0.123874 | 0.064796 | 0/151 | 151/151 |
| 受薪与专业人员 | 161,002,069 | 0.104699 | 0.104703 | 0.059043 | 0.213491 | 0/151 | 133/151 |
| 业主与食利者 | 24,409,692 | 0.104923 | 0.104948 | 0.071045 | 0.016804 | 0/151 | 40/151 |
| 未分类 | 0 | — | — | — | — | — | — |

未分类无可观测分母。若按全体人口的地区和年龄构成赋予该账户，取整前同为 0.104424 分/人/日。

门槛表示无积蓄时，为使该类分到足额资金，整个经济单位需要达到的人均日净收入。各单位用该类人均账单乘以全体居民平均分配权重，再除以该类权重。表中按该类人数加权。纯工资下小农门槛最高，纯经营盈余下工人最高。低于相应本地门槛且无储蓄就买不齐原篮子。真实收入还受就业、销售、生产者现金和税收影响，源码没有固定阶层日薪可据以判定长期贫困。

现金情景只用 open_local 分给居民的 1 天目录需求价值，按人口分摊，不加当日收入。gdp_pc_value 仅调节目录需求，不能直接当可花日薪。取整前现金覆盖最低为斐济殖民地的 1.236 天。表中富裕系数为零的计数仅适用于此情景，正系数仍要通过存货、最低量和阶段预算约束。

[formal_macro/local.rs:292](../../rust/strategic-host/src/formal_macro/local.rs#L292)、[formal_macro.rs:1334](../../rust/strategic-host/src/formal_macro.rs#L1334)、[formal_macro/local.rs:798](../../rust/strategic-host/src/formal_macro/local.rs#L798)、[formal_macro/local.rs:1089](../../rust/strategic-host/src/formal_macro/local.rs#L1089)

## 3. 吃饭、穿衣、取暖和日用的实际权重

下表给出可比较的购买系数。设基价、存货足、B=10,000 分、C=50,000 分、I=15,000 分，可支配额恰好等于 B，储备已满。系数作用于地区实物量，尚未按阶段预算限购。同一层逐品共用系数。未分类一列只显示参数。

| 商品组 | 结算层 | 工人 | 小农 | 受薪 | 业主 | 未分类 |
|---|---|---|---|---|---|---|
| 六种主粮、豆类、油、盐 | survival | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| 普通成衣、煤 | survival | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 |
| 肉、鱼、奶、黄油、罐藏食品、糖茶咖啡 | ordinary | 1.6200 | 1.8000 | 2.4000 | 3.0400 | 2.0000 |
| 棉布、毛呢、皮革与普通鞋具 | ordinary | 1.6200 | 1.8000 | 2.4000 | 3.0400 | 2.0000 |
| 煤油、肥皂、蜡烛与火柴、纸 | ordinary | 1.6200 | 1.8000 | 2.4000 | 3.0400 | 2.0000 |
| 高档衣物、丝织品、可可、烟酒、雪茄、香水、珠宝、瓷器、玻璃、铜、电力 | affluent | 0.4860 | 0.6300 | 0.9600 | 1.2920 | 0.7000 |

- **无独立商品**　鸡蛋无目录项。鞋并入皮革与普通鞋具，蜡烛与火柴共用一项。木柴、蔬菜、生活用水与住房等无 commodity_id。
- **仅替代**　小麦和原木设为生存层，初始篮子均为零。热量替代包含豆类和植物油。木柴的非市场需求不能直接折算为原木订单。
- **目录日需求为零但有居民需求**　黑麦、玉米、稻米、精炼铜、棉布、毛呢。开局资金用目录需求，日结用地区篮子。
- **地区零值**　华南、南亚、热带亚洲、北非的黑麦份额为零。电力仅在大西洋、欧洲大陆和北美的城市篮子中出现。按开局分区，只有法兰西第三共和国、美利坚合众国有正基量。
- **取整归零**　西属西非的业主账户 111 人。成衣、黑麦和盐低于一个毫单位。即使有现金也会归零。JSON 的 lost_to_milli 记录初次取整消失的项，lost_to_scale 记录开局情景中再乘系数后消失的项。

### 各地区的主粮热量份额和标准成本

地区按人口池根 ID 和地名匹配。95 个经济单位、175,090,309 人使用 Other。清朝按池名中的北方地名区分南北。地区规则不能当作逐民族偏好。每成人当量的主粮预算为 1,480 千卡。表内主粮占比为城市百分比，乡村将面包份额的 15% 转给面粉。每人按一个成人当量计，乡/城成本为取整前分/人/日。

| 地区 | 面包 | 面粉 | 稻米 | 玉米 | 薯 | 黑麦 | 寒冷/市场燃料 | 乡成本 | 城成本 |
|---|---|---|---|---|---|---|---|---|---|
| Atlantic | 68 | 6 | 2 | 2 | 19 | 3 | 1.28/0.62 | 0.182133 | 0.206418 |
| Continental | 54 | 9 | 1 | 2 | 24 | 10 | 1.75/0.48 | 0.172655 | 0.194836 |
| Mediterranean | 59 | 19 | 3 | 10 | 8 | 1 | 0.65/0.27 | 0.144637 | 0.156196 |
| NorthAmerica | 45 | 13 | 2 | 23 | 14 | 3 | 1.28/0.62 | 0.157314 | 0.178929 |
| EastAsia | 4 | 10 | 70 | 7 | 7 | 2 | 0.92/0.26 | 0.099194 | 0.105196 |
| NorthChina | 2 | 49 | 15 | 25 | 7 | 2 | 1.75/0.48 | 0.123884 | 0.140028 |
| SouthChina | 1 | 14 | 65 | 13 | 7 | 0 | 0.43/0.13 | 0.088121 | 0.090096 |
| SouthAsia | 1 | 28 | 50 | 17 | 4 | 0 | 0.2/0.11 | 0.085628 | 0.086956 |
| TropicalAsia | 1 | 4 | 75 | 14 | 6 | 0 | 0.2/0.11 | 0.083774 | 0.085102 |
| LatinAmerica | 13 | 14 | 13 | 45 | 14 | 1 | 0.48/0.16 | 0.096948 | 0.100859 |
| NorthAfrica | 40 | 27 | 9 | 21 | 3 | 0 | 0.43/0.13 | 0.118917 | 0.125419 |
| SouthernAfrica | 15 | 16 | 3 | 57 | 8 | 1 | 0.65/0.27 | 0.098496 | 0.104946 |
| Other | 18 | 19 | 26 | 25 | 11 | 1 | 0.48/0.16 | 0.103870 | 0.108362 |

人口年龄段 0–4、5–12、13–17、18–34、35–64、65 岁以上的当量依次为 0.49、0.68、0.86、1.0、1.05、0.87，未知为 0.89。日质量项按成人当量，年件数按总人口除以 365。城市系数 1.25，乡村 0.85。煤按 (0.24+0.42×寒冷)×min(0.92,市场燃料×城乡系数) 千克，成衣每人每年 1.55+0.55×寒冷 件。

鱼的系数在东亚和热带亚洲为 2.1，在华北、欧洲大陆和南亚为 0.55，其余为 1。乳品系数在东亚、热带亚洲和华南为 0.24，在大西洋、欧洲大陆和北美为 1.35，其余为 0.8。茶系数在东亚、华北、华南和南亚为 1.9，在拉美和地中海为 0.4，其余为 0.85。咖啡按 0.006×(1.5−0.44×茶系数) 千克。

[formal_population/profiles.rs:12](../../rust/strategic-host/src/formal_population/profiles.rs#L12)、[formal_population/profiles.rs:58](../../rust/strategic-host/src/formal_population/profiles.rs#L58)、[formal_population/households.rs:232](../../rust/strategic-host/src/formal_population/households.rs#L232)、[formal_population/households.rs:323](../../rust/strategic-host/src/formal_population/households.rs#L323)

### 开局分区和年龄加权的实例

| 经济单位 | 食物含盐 | 成衣 | 煤 | 生存合计 | 开局现金/人 |
|---|---|---|---|---|---|
| 大清帝国 | 0.070973 | 0.004729 | 0.012230 | 0.087933 | 0.204220 |
| 大日本帝国 | 0.072078 | 0.004788 | 0.010263 | 0.087129 | 0.205988 |
| 荷属东印度 | 0.065952 | 0.003866 | 0.002196 | 0.072014 | 0.203867 |
| 美利坚合众国 | 0.103519 | 0.005249 | 0.033857 | 0.142625 | 0.219426 |
| 法兰西第三共和国 | 0.128744 | 0.005249 | 0.032467 | 0.166460 | 0.213768 |
| 德意志帝国 | 0.115873 | 0.005851 | 0.029461 | 0.151185 | 0.213414 |
| 埃及赫迪夫国 | 0.091443 | 0.004160 | 0.003389 | 0.098993 | 0.205635 |
| 巴西合众国 | 0.072890 | 0.004224 | 0.004247 | 0.081361 | 0.205635 |

## 4. 企业、政府和组织的实际出口

目录有 48 条配方和 72 个固定工业厂址。正式宿主还会按市场、资源、劳动和资金增设厂企，运行中可新增作坊和完工厂。下文厂址数只统计工业名录，配方数表示用途，均不代表当日生产。

AI 每 28 天复核一次。第二期结束前缺少两期盈利记录。每单位日产能的维护用料按目录毫单位计，煤炭 50、生铁 10、锯材 20、钢材 10。货运配方对应 14 个固定站点，每批用 2 吨煤和 0.2 吨锯材产出 30 个百吨公里服务单位。7 个固定厂址可产铁路设备。

社会名录有 206 个组织，分布在 58 个政体。其余政体在 JSON 中保留空计数。历史事件有 22 个采购选项，买方为 5 家商号。面粉 1 项、棉布 1 项、毛呢 1 项、纸张与纸板 19 项。

| 主体 | 状态 | 实际流向 | 缺口或边界 | 建议优先级 |
|---|---|---|---|---|
| 1. 开局与生产补料 | 实物投入 | 动态市场工厂用认购金购开局料。日结先用厂存和预付料，不足部分按投入价扣成本、扣库存。直供批次在产地消耗。净盈余入企业账，工资与私企发票共用生产清算资金。 | 固定厂的开局备料不能算当日采购。一般日结按净额清算，不能把每项投入都记成企业账户向市场逐笔转账。 | — |
| 2. 企业间交货 | 实物交割 | 既有供货关系按订单交粮。交货成功更新双方货量和账款。商号事件另有主体、数量和本地现货核价。 | 订单、可选事件和已交付货物须分开计数。商号采购不代表社会组织采购。 | — |
| 3. 工厂维修与折旧 | 有条件实购 | AI 分批复核开局工业目录。排除玩家直管、异常经营、未结贷款、停产与限产等情况。连续两期盈利且边际收益为正、可复工时，预留营运资金，再按较小一期盈余的至多 1/4 逐项购买。成交即耗用。 | 未见设备随时间磨损、定期折旧或漏修反馈到有效产能。预算或库存不足可跳项。接管减产另有触发。 | P1 |
| 4. 机器扩产 | 实购增产 | AI 要求订单缺口、利润、投入可行性和融资能力。留存收益或银行贷款购入 1000 毫单位通用机械，付款扣库后日容量加一批并增加设备价值。 | 没有直接采购水泥或钢材的扩产清单。钢、铜、煤可通过机器生产配方间接拉动。 | — |
| 5. 财政或自筹施工 | 付费与工期 | 商号申请扩建或建新厂。国库或企业向目标市场收款账户按每平方米 1 分付款。有效施工每满一天推进 36 平方米的工期，完工注册生产线。 | 施工前未见水泥、钢材、机器等工程用料扣库。已付款和等待工期可满足经济侧完工条件。 | P0 |
| 6. 货运与铁路 | 间接消耗 | 大宗货运预订运力并支付货款和运费。目的端运费折成货运服务订单信号。货运配方开工才消耗煤和锯材。 | 运费没有逐票核销货运服务库存。未见铁路设备作为线路扩建或更新的必需投入。没有证据表明每次运输都直接烧煤。 | P0 |
| 7. 国库与救济 | 实购或征用 | 税收进入国库。地区赈济买现货并增加消费、减少未满足量。非战时满足盈余和债务条件可购主粮进救济库，日结先抵居民篮子。危机征用转库存，无购买收入。 | 官员口粮补贴直接进个人账户。救助银行和拨款也不等于商品成交。未见一般行政办公耗材的周期订单。 | P1 |
| 8. 公企与财政出资 | 归属有条件 | 生产结算和现金统计按政府主体或政府发起的施工账户认定公有。登记厂企可走统一投入结算。AI 财政代付的项目发起人仍为商号。 | 财政出资不自动变更产权。未发现所有政府都有公企或由国库统一代购日常原料的依据。 | P1 |
| 9. 军队采购 | 实购 | 陆军日结与海军行动均存在国库付款、本地报价、现货扣减及市场入账。海运给养也有采购调用。 | 仅统计经济接口。可执行入口和实际成交频次须分开，不能把运输可达或编制规模当作已购数量。 | — |
| 10. 商会、财团、工会、政党等 | 基金仅有资金流 | 名录登记时无企业、场址、账户和商品。协调人可另开零余额基金。会费、圈存、救济、服务费、转账、拨款和资本交易经过账本。财团另可在条件满足时设银行。 | 基金服务费只有金额和收款企业，无商品、数量、报价、扣库或收货。未见自动采购或日耗。不能把登记数当作有余额的基金数。 | P0 |

### #313 基金和优先补齐项

| 记录类型 | 组织数 | 现有出口 | 建议先接的商品 |
|---|---|---|---|
| 商会与辛迪加 | 17 | 会员基金可付服务费 | 有会议或发布活动时购纸、照明用品 |
| 财团 | 25 | 会员基金，另有银行资本入口 | 区分金融认购和日常耗材 |
| 工会 | 28 | 可解冻救济款付会员 | 实物救济订单购粮或成衣，按领取量核销 |
| 政党 | 92 | 基金转账和服务费 | 按印刷活动购纸，缺货时缩减印量 |
| 议会派系、秘密与地下组织 | 44 | 相同会员基金接口 | 按已授权的具体活动采购 |

1. P0 居民小额需求　按市场、阶层和商品保留不足一个毫单位的数量，累计够量后再下单。先覆盖成衣、盐等生存品。避免每天强制整件购买。
2. P0 组织采购　复用基金权限、预留款、本地现货报价和支付回调。订单记录买方、地点、商品、数量及用途。支付成功后只扣一次库存，发放和活动耗用分别记账。现金救济保持独立。
3. P0 工程用料　将预算拆成施工服务和材料，按已交付的水泥、钢材等限制进度。已购机器不得重复计费。
4. P0 运输需求　用运单核销可交付服务，缺口反馈给货运生产。铁路扩容和更新按设备到货生效。货运配方已用煤时避免逐票再扣煤。
5. P1 折旧与公有资产　分开登记设备账面价值、可用产能、维修欠账和产权。按实际使用累积维修需求，漏修影响可用产能。给行政办公单设预算，避免把财政代付认定成公有产权。

### 非居民路径的源码位置

1. 开局与生产补料　[formal_bootstrap/opening.rs:545](../../rust/strategic-host/src/formal_bootstrap/opening.rs#L545)、[formal_enterprise/industry.rs:226](../../rust/strategic-host/src/formal_enterprise/industry.rs#L226)、[formal_step.rs:250](../../rust/strategic-host/src/formal_step.rs#L250)、[formal_macro/local.rs:1055](../../rust/strategic-host/src/formal_macro/local.rs#L1055)、[formal_enterprise/market_production.rs:300](../../rust/strategic-host/src/formal_enterprise/market_production.rs#L300)、[formal_enterprise/market_production.rs:464](../../rust/strategic-host/src/formal_enterprise/market_production.rs#L464)、[formal_ledger/producer_clearing.rs:119](../../rust/strategic-host/src/formal_ledger/producer_clearing.rs#L119)
2. 企业间交货　[formal_organization_activity.rs:292](../../rust/strategic-host/src/formal_organization_activity.rs#L292)、[formal_enterprise/material.rs:170](../../rust/strategic-host/src/formal_enterprise/material.rs#L170)、[formal_events.rs:642](../../rust/strategic-host/src/formal_events.rs#L642)
3. 工厂维修与折旧　[formal_ai.rs:128](../../rust/strategic-host/src/formal_ai.rs#L128)、[formal_ai/industry.rs:22](../../rust/strategic-host/src/formal_ai/industry.rs#L22)、[formal_ai/industry.rs:197](../../rust/strategic-host/src/formal_ai/industry.rs#L197)、[formal_enterprise/credit_market.rs:73](../../rust/strategic-host/src/formal_enterprise/credit_market.rs#L73)、[formal_finance/credit_world.rs:278](../../rust/strategic-host/src/formal_finance/credit_world.rs#L278)
4. 机器扩产　[formal_ai/industry.rs:227](../../rust/strategic-host/src/formal_ai/industry.rs#L227)、[formal_finance/credit_world.rs:146](../../rust/strategic-host/src/formal_finance/credit_world.rs#L146)
5. 财政或自筹施工　[formal_ai.rs:355](../../rust/strategic-host/src/formal_ai.rs#L355)、[formal_ai.rs:424](../../rust/strategic-host/src/formal_ai.rs#L424)、[formal_enterprise/construction_economy.rs:93](../../rust/strategic-host/src/formal_enterprise/construction_economy.rs#L93)、[formal_enterprise/construction_economy.rs:122](../../rust/strategic-host/src/formal_enterprise/construction_economy.rs#L122)
6. 货运与铁路　[formal_macro.rs:941](../../rust/strategic-host/src/formal_macro.rs#L941)、[formal_enterprise/market_production.rs:208](../../rust/strategic-host/src/formal_enterprise/market_production.rs#L208)、[formal_enterprise/market_production.rs:220](../../rust/strategic-host/src/formal_enterprise/market_production.rs#L220)
7. 国库与救济　[formal_finance.rs:590](../../rust/strategic-host/src/formal_finance.rs#L590)、[formal_ai/government.rs:91](../../rust/strategic-host/src/formal_ai/government.rs#L91)、[formal_ai/government.rs:240](../../rust/strategic-host/src/formal_ai/government.rs#L240)、[formal_regime/district_policy.rs:172](../../rust/strategic-host/src/formal_regime/district_policy.rs#L172)、[formal_macro/local.rs:1270](../../rust/strategic-host/src/formal_macro/local.rs#L1270)、[formal_macro/crises.rs:57](../../rust/strategic-host/src/formal_macro/crises.rs#L57)、[formal_macro/local.rs:735](../../rust/strategic-host/src/formal_macro/local.rs#L735)、[formal_organization_registration.rs:408](../../rust/strategic-host/src/formal_organization_registration.rs#L408)
8. 公企与财政出资　[formal_economy_read.rs:143](../../rust/strategic-host/src/formal_economy_read.rs#L143)、[formal_enterprise/settlement.rs:54](../../rust/strategic-host/src/formal_enterprise/settlement.rs#L54)、[formal_ai.rs:366](../../rust/strategic-host/src/formal_ai.rs#L366)、[formal_enterprise/construction_economy.rs:54](../../rust/strategic-host/src/formal_enterprise/construction_economy.rs#L54)
9. 军队采购　[formal_army.rs:556](../../rust/strategic-host/src/formal_army.rs#L556)、[formal_army/ordnance.rs:160](../../rust/strategic-host/src/formal_army/ordnance.rs#L160)、[formal_navy/operations.rs:213](../../rust/strategic-host/src/formal_navy/operations.rs#L213)、[formal_navy/landing.rs:216](../../rust/strategic-host/src/formal_navy/landing.rs#L216)
10. 商会、财团、工会、政党等　[formal_organization_registration.rs:43](../../rust/strategic-host/src/formal_organization_registration.rs#L43)、[formal_organization_registration/directory.rs:203](../../rust/strategic-host/src/formal_organization_registration/directory.rs#L203)、[formal_organization_registration/funds.rs:80](../../rust/strategic-host/src/formal_organization_registration/funds.rs#L80)、[formal_organization_registration/funds.rs:113](../../rust/strategic-host/src/formal_organization_registration/funds.rs#L113)、[formal_organization_registration/funds.rs:146](../../rust/strategic-host/src/formal_organization_registration/funds.rs#L146)、[formal_organization_registration/funds.rs:232](../../rust/strategic-host/src/formal_organization_registration/funds.rs#L232)、[formal_ai/industry.rs:124](../../rust/strategic-host/src/formal_ai/industry.rs#L124)

## 5. 全目录逐品核对

基量为 13 个地区 × 城乡标准篮子的最小至最大日量，按每百万名 18–34 岁居民计。仅替代项初值为零。配方列只数作为生产投入的配方。原料用途为零仍可能有维修、采购、事件或手动交易等出口。黄麻、天然橡胶、水泥和铁路设备均缺少自动居民入口和配方投入。

| 目录 ID | 商品 | 基价分/单位 | 居民层 | 标准基量/百万 | 投入配方数 | 对应固定厂址 |
|---|---|---|---|---|---|---|
| wheat | 小麦 | 120/吨 | 热量替代 | 0 | 1 | 1 |
| rye | 黑麦 | 105/吨 | survival | 0–43.78698 | 0 | 0 |
| maize | 玉米 | 95/吨 | survival | 8.131868–231.7582 | 1 | 0 |
| rice | 稻米 | 135/吨 | survival | 4.157303–311.7978 | 0 | 0 |
| potatoes | 马铃薯 | 60/吨 | survival | 57.66234–461.2987 | 0 | 0 |
| pulses | 豆类 | 145/吨 | survival | 50 | 0 | 0 |
| flour | 面粉 | 185/吨 | survival | 16.26374–200.4505 | 1 | 0 |
| bread | 面包 | 265/吨 | survival | 4.894942–391.5953 | 0 | 0 |
| meat | 鲜肉 | 520/吨 | ordinary | 56.95–83.75 | 1 | 0 |
| fish | 鱼类 | 410/吨 | ordinary | 14.85–56.7 | 1 | 0 |
| milk | 鲜奶 | 110/吨 | ordinary | 32.4–182.25 | 1 | 0 |
| butter | 黄油及食用脂 | 640/吨 | ordinary | 2.16–12.15 | 0 | 0 |
| preserved_food | 罐藏与腌制食品 | 460/吨 | ordinary | 10.2–15 | 0 | 0 |
| sugar | 糖 | 300/吨 | ordinary | 24.65–36.25 | 1 | 0 |
| salt | 食盐 | 55/吨 | survival | 10 | 2 | 1 |
| coffee | 咖啡 | 920/吨 | ordinary | 3.984–7.944 | 0 | 0 |
| tea | 茶叶 | 1100/吨 | ordinary | 1.28–6.08 | 0 | 0 |
| cocoa | 可可 | 980/吨 | affluent | 0.935–1.375 | 0 | 0 |
| tobacco | 烟草 | 760/吨 | affluent | 1.7–2.5 | 1 | 0 |
| oilseeds | 油料作物 | 180/吨 | 无 | 0 | 1 | 0 |
| vegetable_oil | 植物油 | 440/吨 | survival | 19.711–24.3064 | 4 | 1 |
| livestock | 牲畜 | 850/百头 | 无 | 0 | 1 | 1 |
| raw_cotton | 原棉 | 390/吨 | 无 | 0 | 1 | 5 |
| wool | 羊毛 | 720/吨 | 无 | 0 | 1 | 3 |
| raw_silk | 生丝 | 2600/吨 | 无 | 0 | 1 | 0 |
| jute | 黄麻 | 260/吨 | 无 | 0 | 0 | 0 |
| hides | 生皮 | 440/吨 | 无 | 0 | 1 | 0 |
| natural_rubber | 天然橡胶 | 1550/吨 | 无 | 0 | 0 | 0 |
| coal | 煤炭 | 85/吨 | survival | 30.294–602.64 | 21 | 36 |
| coke | 焦炭 | 145/吨 | 无 | 0 | 2 | 10 |
| iron_ore | 铁矿石 | 70/吨 | 无 | 0 | 1 | 1 |
| pig_iron | 生铁 | 240/吨 | 无 | 0 | 1 | 9 |
| steel | 钢材 | 430/吨 | 无 | 0 | 5 | 24 |
| copper_ore | 铜矿石 | 180/吨 | 无 | 0 | 1 | 2 |
| copper | 精炼铜 | 980/吨 | affluent | 0.34–0.5 | 3 | 5 |
| crude_petroleum | 原油 | 130/吨 | 无 | 0 | 1 | 2 |
| kerosene | 煤油及照明油 | 310/吨 | ordinary | 12.032–15.296 | 0 | 0 |
| timber | 原木 | 95/吨 | 煤炭缺货替代 | 0 | 3 | 0 |
| lumber | 锯材 | 180/吨 | 无 | 0 | 3 | 33 |
| phosphate_guano | 磷矿与鸟粪肥 | 210/吨 | 无 | 0 | 1 | 2 |
| nitrates | 硝石与硝酸盐 | 360/吨 | 无 | 0 | 2 | 2 |
| sulfur | 硫磺 | 250/吨 | 无 | 0 | 1 | 2 |
| limestone | 石灰石 | 38/吨 | 无 | 0 | 4 | 11 |
| industrial_chemicals | 基础化学品 | 680/吨 | 无 | 0 | 7 | 2 |
| paper_pulp | 纸浆 | 240/吨 | 无 | 0 | 1 | 0 |
| electricity_service | 电力服务 | 75/兆瓦时 | affluent | 0–5.479452 | 0 | 0 |
| freight_service | 货运能力 | 90/百吨公里 | 无 | 0 | 0 | 0 |
| cotton_cloth | 棉布 | 760/吨 | ordinary | 4.25–6.25 | 1 | 0 |
| wool_cloth | 毛呢 | 1180/吨 | ordinary | 0.4–3.5 | 2 | 0 |
| clothing | 普通成衣 | 850/千件 | survival | 4.547945–6.883562 | 0 | 0 |
| leather_goods | 皮革与普通鞋具 | 980/千件 | ordinary | 1.561644–1.986301 | 0 | 0 |
| soap | 肥皂 | 520/吨 | ordinary | 7.225–10.625 | 0 | 0 |
| candles_matches | 蜡烛与火柴 | 470/吨 | ordinary | 2.5 | 0 | 0 |
| paper | 纸张与纸板 | 620/吨 | ordinary | 5.61–8.25 | 0 | 0 |
| glass | 平板玻璃与普通玻璃器 | 540/吨 | affluent | 2.55–3.75 | 3 | 0 |
| cement | 水泥 | 125/吨 | 无 | 0 | 0 | 0 |
| machinery | 通用机械 | 2600/标准机组 | 无 | 0 | 2 | 19 |
| railway_equipment | 铁路设备 | 9200/标准车组 | 无 | 0 | 0 | 0 |
| small_arms | 轻武器 | 5800/千支 | 无 | 0 | 0 | 0 |
| ammunition | 弹药 | 7600/百万发 | 无 | 0 | 0 | 0 |
| fine_clothing | 高档衣物 | 1800/百套 | affluent | 2.794521–4.109589 | 0 | 0 |
| silk_goods | 丝织品 | 2200/百匹 | affluent | 0.5821918–0.8561644 | 1 | 0 |
| perfume_cosmetics | 香水与高档化妆品 | 2500/百箱 | affluent | 2.520548 | 0 | 0 |
| jewelry_watches | 珠宝与钟表 | 6800/百件 | affluent | 0.6027397 | 0 | 0 |
| porcelain_fine_glass | 瓷器与高档玻璃器 | 1700/百箱 | affluent | 3.835616 | 0 | 0 |
| fine_wine_spirits | 高档葡萄酒与烈酒 | 1500/吨 | affluent | 10.2–15 | 0 | 0 |
| cigars | 雪茄与高档烟草制品 | 2400/百万支 | affluent | 0.001443836–0.002123288 | 0 | 0 |

## 复算

在仓库根目录用 Python 3.10 以上版本运行。只需标准库。

~~~sh
python -B tools/audit_1900_household_and_org_demand.py
python -B -m unittest discover -s tools -p test_audit_1900_household_and_org_demand.py
~~~

输入包括 [商品和配方](../../data/alpha/commodity_market_1900.json)、[需求层和偏好](../../data/alpha/household_demand_1900.json)、[经济表](../../data/alpha/historical_world_economy_1900/countries_compact.json)、[人口清单](../../data/historical_population_1900/runtime-manifest.json)、[政体](../../data/world_map/historical/political_units_1900.json)、[人口对应表](../../data/world_map/historical/major_economy_polity_crosswalk_1900.json)、[厂址](../../data/world_map/historical/industrial_enterprises_1900.json)、[社会组织](../../data/world_map/historical/civic_organizations_1900.json)和[事件](../../data/world_map/historical/events_1900.json)。

脚本读取 Rust 地区与阶层表，在 Python 复算开局静态量。结算公式和非居民路径按本基点人工核读。源码变更时需重新核读。未执行 Rust、存档或游戏日结，不推断运行时成交量。
