# WWO　1900 开局后 1 至 12 个月核心逻辑审计

**结论。** 两条信用凭据结转路径存在存档恢复被拒的条件。其中个人贷款可能在现金和信用差额均为零时失败。市场侧最值得先查三处。低报价会压掉同中心高报价，未送达的短驳货会冲减中心进口缺口，停工企业的剩余预付料会妨碍改造。没有足够源码证据认定全图必然通缩、所有外贸永久停摆或所有战争都会留下封锁。

**证据范围。** 仅审阅本机工作树源码。根目录为 `D:\programs\WWO\wwo-population-foundation-v32`。正文的 Rust 文件位置均相对 `rust/strategic-host/src/`，末表给出仓库相对路径。另一窗口在并发编译与提交，行号以各次读取时为准。未冻结版本，未读取存档、实机日志或 JSON，未运行游戏或测试。下文日期、金额反例均为源码条件推演。所有触发频率、影响户数、长期持续性及用户所述 544 家停产的具体成因均为**待实机核验**。

**优先级。** 本报告把满足触发条件后无法恢复存档的阻断风险列为 P0。未证实默认开局有必现的全局运行死锁。P1 指可反复出现的失衡或状态滞留。P2 指特定边界、观测或调度瑕疵。按后果分级，不能据此推断默认 AI 的发生概率。末尾列前十项和最小修复方向。

## 1　资金回流、现金守恒和信用对账

### 两个差额各查什么

`formal_ledger.rs:505–518` 的 `cash_conservation()` 返回两个数。核对差额时，用本币余额合计减派生存款负债，再减期初基数、累计发行和回笼形成的净基数。资金从一个账户转到另一个账户后即使长期不能花，这一差额仍可为零。

`formal_economy_read.rs:79–81,112–115,208–212,224–231,326–333` 从资本、实收利息、还本、放款、贵金属柜台净额、客户存款净额、退股、汇费、未还线路债和其他净结算重建银行余额，再与含准备金的银行账面余额比较。两侧都扣除派生存款负债。遗漏一张放款回执会高估重建余额，即使现金并未消失。

### P0　个人贷款正常结清后，历史记录可能无法通过恢复校验

**入口。** `formal_finance/personal_market.rs:96–128,137–174` 以玩家为借款人，直接发放并允许提前还清。合格同中心非关联银行、玩家可用现金至少 1,000 生丁、借款 500 生丁且当日还清，是一组可检查的输入。`formal_finance/personal_market_tests.rs:277–300` 有同日借还调用，未执行。未证实正式界面在默认流程中调用该接口。

**结转。** 最后一笔流水超过 7 天后，若无争议、无破产且贷款已经结清，`formal_step.rs:499` → `formal_freight.rs:258` → `formal_finance/private_credit.rs:368–385` 将借款人写入 loan_carry.borrowers。仅豁免特定回收等流水，未豁免 personal_ 合同。历史记录非空即序列化，见 `formal_finance/private_credit.rs:278–284,314–315`。

**冲突。** `formal_bootstrap/opening.rs:93,120,132` 中玩家键以 person: 开头。`formal_enterprise/industry.rs:194`、`formal_bootstrap/market_party.rs:11–16`、`formal_finance/credit_validation.rs:267–280` 要求企业站点键对应工厂组织。恢复时 `formal_save_native.rs:192,291,660–662` → `formal_finance/credit_validation.rs:93–99` 要求历史借款人全部存在于 credit.sites。玩家不能通过这一条件，可被判为 invalid private credit carry。`formal_finance/credit_validation.rs:25–30` 中本金收付等额结转，利息保留，现金和信用差额均可正常。

**最小修复。** 在历史借款人中保留主体类型，分别核验人物与企业。读取旧档时识别旧玩家键并核实人物身份，不放宽对未知主体的校验。

### P0　同名短贷和未到期贴现的回执可被一起删除

**入口。** `formal_bootstrap.rs:1940–1943`、`formal_finance/credit_orders.rs:50–58`、`formal_finance/credit_world.rs:146–154` 接受外部合同编号。`formal_finance/private_credit.rs:565–570,591–594` 与 `formal_finance/institution_clearing.rs:39–48,117–124,139–162` 各自在本类内检查重复。回执自身有不同前缀，但普通贷款和承兑贴现都能写入相同 reference 和 loan_issue 类型。`formal_ledger.rs:1053–1067` 的回执检查不能隔离不同回执共用的合同引用。`formal_finance/private_credit.rs:404–408,591–592` 中的 private_credit:issue:x 与贴现的 private_credit:institution:x:advance 自身不重名。

**最短触发链。** 这是源码条件推演，未执行。第 0 日，同一营业银行有足够资金，向合格企业发放 1 日单期普通贷款 x，同时办理 30 日承兑贴现 x。第 1 日贷款足额还清，贴现仍有效。此后无同名新流水、无争议、无破产。至第 9 日，最后回执已早于 7 天保留线。见 `formal_finance/private_credit.rs:623–656,673–675`、`formal_ledger/finality.rs:7`。

**误删及后果。** `formal_step.rs:499` → `formal_freight.rs:258–259` → `formal_finance/private_credit.rs:368–385`。先按已偿普通贷款折叠，后收集活跃编号。保护条件没有隔离同名贴现。普通贷款被结转，贴现垫款回执随同名流水一起消失。现金差不因删除凭据而变，信用差可增加 **票面额减贴现费**。`formal_save_native.rs:291,662` → `formal_finance/credit_validation.rs:25–55,117` → `formal_finance/institution_clearing.rs:237–239` 会在恢复校验时找不到有效回执。风险是存档恢复被拒，文件解析本身可以成功。外部接口可构造该条件，默认 AI 是否生成同名合同待实机核验。

**最小修复。** 结转和删除都用合同类别与编号组成的键。先收集全部活跃引用。旧存档若同名且归属不明确，保留冲突回执，停止该组折叠。

### P1　清算银行的现款被未清敞口挡住

`formal_finance/credit_world.rs:53–95,496–499` → `formal_finance/bankruptcy.rs:193–204,253–314` → `formal_finance/private_credit.rs:498–516`。营业时可在准备金限制内部分提款。进入 WindingDown 后仍能登记请求，可提款额为零。只要还有线路债面额、未结贷款或未到期票据，清算就在分现款前返回。

`formal_finance/corridor_works.rs:189` 认购线路债会增加敞口。`formal_finance.rs:298–328,866–868` 违约可展期，真正还本才减少面额。长期无款的债务人可能令其他存户一直拿不到银行现有现金。Closed 后迟到回收可优先弥补存款减记，但该出口要求先走完清算。未发现这条路径直接破坏现金恒等式。建议按受偿顺位和比例先支付无争议现金，保留剩余债权及后续分配记录。

### P2　无股东快照的清算余款留在托管账户

`formal_finance/bankruptcy.rs:217–242` → `formal_finance/credit_resolution.rs:280–305,323–335`。无可识别股东且清偿后有余款时，资金转入 `account:estate_equity:{borrower}`。`formal_finance/credit_resolution.rs:255–270` 要求恢复时余额等于累计未认领额。审阅路径中未找到认领出口。托管保留了所有权凭证，资金未被销毁。建议增加有身份依据的认领交易，并同步减记未认领净额。

### 资金路径逐项复核

当前源码未见能把全部资金操作一一对应到 Batch J 至 P 的明确字母标记。下表按实际入口、扣款和退出路径列示，批次归属待核。仓内未找到独立的 `remittances.rs`，汇款逻辑分布在下列调用点。

|路径|触发、资金去向和出口|守恒判断及定位|
|---|---|---|
|私人汇款、殖民汇款|私人汇款本金直达收款人，手续费同批进银行。背景工资记录实付分摊，殖民汇款直转国库|该路径未见封锁后挂在途现金池。见 `formal_ai.rs:293`、`formal_ai/autonomy.rs:201–274`、`formal_finance/institution_clearing.rs:72–77,89–103,165–197`、`formal_macro/local/background_wages.rs:313–320`、`formal_finance.rs:618–643`|
|承兑贴现|先冻结足额票面，垫款失败即解冻。到期核足票面后同批解冻付款，不重新检查海上封锁|未见该批内重复支付。另有上文同名回执误删风险。见 `formal_ledger.rs:719–742`、`formal_finance/institution_clearing.rs:48–69,199–220`|
|再贴现|用柜台现款并锁同额黄金，违约阻止新垫款。兑付时分银行净本金和利息、柜台本金、国库费用。清算轮先兑票，再贴现，再提款|再贴现垫款进入 other_settlements_net，未见直接增发。见 `formal_finance/rediscount.rs:40–87`、`formal_currency/banknotes.rs:329–357`、`formal_finance/credit_validation.rs:31–55`、`formal_finance/credit_world.rs:496–499`|
|余额、截断及反冲|一批内逐账户预检借贷合计、可用余额和上限，再更新。融资结账失败另有反冲，截断主要限制可付额|未找到负余额直接归零增发的实例。单批预检不覆盖跨批失败。见 `formal_ledger.rs:1626–1654`、`formal_ledger/producer_clearing.rs:245–276,283–304,358–362`|
|组织、驻军、欠饷|驻军税款按控制率上缴，余款留本单位。有上级时由上级付饷，无上级才由本部支付。欠饷仅按实付减记，余款滚存|默认控制率 100%。低于 100% 且长期有上级时，单位资产可闲置。换上级保留资产，未找到固定清扫。见 `formal_army/organization.rs:41–46`、`formal_finance.rs:1195`、`formal_army/organization_finance.rs:135–164,237–257,268–317`、`org_core/finance.rs:61–90`、`org_core/mod.rs:435–451`、`formal_step.rs:575`|
|国债、关税质押、停兑|违约展期和未收回线路债能拖延清算。关税留存、存量付款与纸币恢复使用不同条件|见本节银行清算及第 5 节。未证实全图资金永久单向流失|

**P2　生产者清算分批提交，中途失败可能无法原时刻重试。** `formal_enterprise/settlement.rs:502` → `formal_macro/local.rs:1151–1161,1184–1196` → `formal_ledger/producer_clearing.rs:313–345,385–421`。先向住户和市场记账，再逐厂付款或发奖金。若后一批因共享收款账户合计越界或回执冲突失败，前批仍已提交，应付额尚未同步扣减。同刻重试又受第 314 行的重复保护。`formal_step.rs:330–340` 对失败回钟，不回滚已记账收据。`formal_ledger/market_budget.rs:15–25` 的站点前缀校验也在后续路径，但 `formal_macro/local.rs:987–991` 对读档供应方已有过滤。

正常开局能否触发后批失败待实机核验。即使发生，前批本身仍可能借贷平衡。建议提交前按账户汇总预检全部收款上限和回执，或为已提交步骤保存可重入进度。

**P2　银行转账成功后，准备金更新仍可能报错。** `formal_finance/credit_world.rs:46–50` → `formal_finance/private_credit.rs:451–453,472–485,523–540`。存入、增资或救助先划款，登记回执和相应负债或股本，再更新准备金。若银行另有独立冻结，即使仅为 1 生丁，`formal_finance/private_credit.rs:504–508` 尝试按单一准备金编号解冻全部冻结额。`formal_ledger.rs:1159–1164` 可因超额或未知编号拒绝。调用者收到错误，但已划款未撤回，两个总额也未必失衡。建议复用 `formal_finance/private_credit.rs:87–92,577` 的准备金预检，只解冻本编号占用。`formal_finance/personal_market_tests.rs:291–299` 有构造独立冻结的代码，普通玩法中能否到达待实机核验。

## 2　价格发现、撮合和跨区贸易

### 零成交时，调价取决于系统是否承认缺口

`formal_macro/local.rs:2785–2851` 的 `clear_price_for` 以上日价格 p 和基价 b 为锚。订单取成交量加有支付能力的缺口，供应取净产加进口。两者都为零则保留旧价。缺货并有已确认的零售需求时，即使没有成交也可以涨价。仅有工业短缺、无新增供应及成本价差时，确认量受“成交量 × 限在 1 至 7 天的目标天数 + 新增量”约束。成交和新增均为零时，这条通道不能单独抬价。

稀缺涨幅项为稀缺度 × [0.04 × min(b/p, 1) + 0.25 × 材料缺口率]。下调取库存积压和周转降价中的较大项。单日变动限制为 −4% 至 +6%。价格下界为 min(p, max(b/4, 1))，上界为 max(p, min(4b, i32::MAX))。旧价已越界时不会被强拉回区间。内部价格保留百万分之一分精度，正常价格至少 1 分，显示价取整。受限零售要价另受限价约束。见 `formal_macro.rs:66,1713–1748`。

**P1　不足一个成交单位的库存会掩盖空架。** `formal_macro/local.rs:2627–2640,2722–2746` 将零售可卖量按库存 × 1,000 向下取整，保留正尾数。`formal_macro/local.rs:1902–1910,1966–1986,2797–2828` 却按实物库存是否为零确认空架。`formal_macro/warehouse.rs:208–219` 按比例扣损，无法保证消除尾数。

静态反例为 0.0005 吨库存。折算零售可卖量为 0，实物余额大于 0。若连续有资金充足的待购需求，且无成交、无新增、无材料或进口价差，缺口可能持续得不到涨价确认。新到货、耗尽尾数或成本信号可解除。建议共用可售毫单位判空，保留实物尾数供下一批合并。

**买方上限。** `formal_household/demand.rs:31–48,52–76,139–165,175–211,223–239` 固定生存数量因子。普通和富裕品另看现金、收入、储蓄与弹性。零价跳过，实际要价取行情与零售价帽的较低者。能再买的毫单位数至多为 ⌊(已付 + 可用余额) × 1,000 × PRICE_SCALE / ask_ticks⌋ − 已买量，开票向上取整到分。余款按阶层和商品顺序逐项认领未成交量。只有有资金支持的部分进入 open_bids。见 `formal_macro.rs:1727–1735`、`formal_macro/local.rs:1966–1986,2627–2652,2722–2746`。

**P2　同档后序商品可能没有报价。** 卖方报价长期超过可用余额，或前序商品持续用光余款时，缺货量可以很大，有资报价却为零。没有其他成交和供应信号时价格会保持。建议同档按可支付缺额分摊，余数轮转。是否影响特定商品需待实机核验。

### P1　同中心低报价压掉本可成交的工业订单

`formal_macro.rs:1156` 按日清空。`formal_enterprise/market_production.rs:784–823` 在 order > 0 且“已获资批数 × 每批毫量 × 限于 1 至 7 日的目标天数”大于货架毫量时形成缺料订单。每厂上限为投入价 + 500 × 正重置毛利 / (缺料种数 × 每批毫量)。同中心同原料把数量相加，价格上限却取各厂最低值。已有工业订单时还会跳过作坊溢价。见 `formal_enterprise/market_production.rs:443–449`、`formal_macro.rs:703–705`。

**静态反例。** 非鲜加工料每目录单位 1 吨，货架、两厂自储和在途均为零，无直供，资金运力足。当地价和独家卖方批发价均为 100 分/吨，基础运费 20 分/吨，无关税和保险。两厂各缺一种、每批用 1,000 毫单位，重置毛利分别为 20、100 分，上限为 110、150 分/吨。合并后 120 ≥ 110，工业现货询价被跳过。高价厂单独出价时 120 < 150，可过价格关。

`formal_bootstrap/bulk_trade.rs:1105–1126,1161–1162,1274–1279,790` 使用单一上限，实价还要严格低于上限乘数量及可售率。`formal_bootstrap/bulk_trade.rs:298–324` 重排不会抬价。其他卖家、在途到货、后续套利或常线可以解除。建议按可支付价和对应数量分档，逐档扣共享预算。若直接把最低改为最高，会让低价厂的数量也按高价获资。

### 前向补货可能反复选中无法执行的卖家

**P1　普通前向报价过早丢弃备选。** `formal_bootstrap/bulk_trade.rs:136–164,1243–1290` 每日重建供需。普通前向订单按连续吨费和关税先选一家。`formal_bootstrap/bulk_trade.rs:170–250,656–715` 再试算实际整槽、保险、鲜损和发运排期。若首选未通过，直接处理下一项。前一天的补货单已经清掉，未被保留的卖家当天没有接单机会。若次日输入不变，排序可以重现。实际发生频率待实机核验。

现货保留多家候选。机械和部分工业焦炭前向单也有备选，成功后按目标去重。现货报价还会尝试前一整槽、首槽和常规量，部分紧急需求可换宽路。前向单主路预算不够时能缩量，但没有等价的多卖家回退。见 `formal_bootstrap/bulk_trade.rs:262–330,656–715,779–840,1274–1279`、`transport/operations.rs:1003–1005`。建议把现有成功去重和候选重试推广到普通前向订单，用可执行到岸价确定顺序。

**P1　进口参考价可能低于实际成交门槛。** `formal_bootstrap/bulk_trade.rs:121–134,1100–1115,1142–1144,1214–1225,1282–1284` 用向上取整货值、整槽基础运费和关税之和除以发货量，只在参考价高于本地价时上报。`formal_bootstrap/bulk_trade.rs:469–479,779–790,878–886` 的实单还包含拥堵、跨区海保和鲜损，要求到岸报价严格低于买价乘可售率。当参考价等于本地价、实单更贵、当地又只有工业缺口时，若无成交、新供应和其他成本差，`formal_macro/local.rs:1973–1986,2813–2828` 可保持原价。次日可能重复拒单。建议用试排后的到岸支出除以可售数量反馈价格，处理严格不等式，同时保留买方预算上限。空架零售需求、可付溢价的工业订单、批发折价都可能打破这一条件。见 `formal_bootstrap/bulk_trade.rs:1119–1126`、`formal_macro.rs:711–734`。

**P2　同档竞争存在固定顺序。** `formal_bootstrap/bulk_trade.rs:34–50,449–455,1069–1071` 现货先按紧急程度，再按每目录单位净回款、低卖价和固定低索引排序。未见等待时间提升优先级。`formal_macro/short_legs.rs:100–159,168–199` 在中心内先卸货、旧批优先、同批分码头、余货重排，但同市场多中心依固定键序共用现金。如果前序中心每天耗尽可用资金，后序中心可重复拿不到预算。是否长期饥饿待实机核验。建议同档同价轮转，短驳资金按各中心待运额分配。

**煤耗解释的适用范围。** `formal_bootstrap/bulk_trade.rs:79–87,465–479`、`transport/operations.rs:709,1003–1005,1095`、`formal_macro.rs:1302–1316` 的公开运单指派承运账户，未绑定 steam_vessel，仍占槽并计保费。`formal_trade_arbitrage.rs:923–930,1008,1031–1032`、`formal_freight/marine_propulsion.rs:54–79` 对具名蒸汽船另校燃料。不能把缺煤当作所有公开运单失效的共同原因。即使未点具体船型，具名承运人有登记航运工厂时仍可核船、载重、燃料和现金。见 `formal_freight/marine_propulsion.rs:16–70`、`formal_trade_arbitrage.rs:925–940,1008–1032`。跨经济单元的海保按各海段最高风险，基础 25 基点、封锁加 600、近 30 日有损失加 400，按货值向上取整。见 `transport/operations/fleet.rs:223–230`、`formal_macro.rs:1703–1705`、`formal_bootstrap/bulk_trade.rs:785–790`。

**P1　未运到的产地货会抵扣中心进口缺口。** `formal_macro/local.rs:1657–1669,2460–2480` 把产量全部计入 produced，分流短驳的部分未进中心 inventory。`formal_macro/local.rs:415–421,1981–1986` 的对外流量和定价扣除自产自用与留种，未同样剔除未送达产量。`formal_bootstrap/administration/markets.rs:964–984` → `formal_bootstrap/bulk_trade.rs:1100–1105,1142–1144` 再用日产抵扣进口缺口。

当产地量足而车费、工时或码头受阻，中心实到可为零，daily_deficit 也可为零。远期进口目标下降，替代价询价可能跳过。`formal_macro/short_legs.rs:50–60` → `formal_macro/local.rs:2284–2292` 还可能把有路线但无车费的库存计入补给，抑制非主粮生产。紧急目标、冬储和实货检查仍在，不能断言所有进口停止。建议把产地生产、已发在途、实际入仓分列。以可交付量计算中心供需，避免重复扣除在途。

**P2　储粮消费后仍使用购前的有资缺口。** `formal_household/demand.rs:223–239` 用钱包副本计算 unfilled_funded。`formal_macro/local.rs:2646–2686` 随后可用实际余款购季节储粮，留 7 日基础费，未减去普通品未成交意向。`formal_macro/local.rs:2722–2746,1966–1986` 仍引用旧缺口。如果购粮后可支配余额不足，定价与补货信号会高于当时支付能力。未见实际扣款两次。建议储粮开票后重算可支付缺口，原意向另存。发生率待实机核验。

## 3　停工、破产、罢工与工资归属

**544/629 停产、0 破产、0 罢工在逻辑上可以同时成立。** 这三个数字来自用户所述的实机观察。源码只能说明触发条件彼此独立。具体 544 家的停因、持续天数及工会覆盖均待实机核验。

|状态|进入、保持和退出条件|源码|
|---|---|---|
|停产|按当地重置价扣投入和工资。非正毛利且无保供时停产，现金、订单和缺料可分别限产。运营指令可能覆盖首要停因。零产出不扣当日投入、资源和工时。复工后次日上限可按已完成班次加一恢复| `formal_enterprise/market_production.rs:638–644,707–713,743–756,875–887`、`formal_enterprise/settlement.rs:426–445,454–497`|
|调整|工资参考取旧参考和当期计件基准的较低者，工艺小时价下限为 1 毫生丁。未发现每停一天就自动继续降薪的规则。AI 在满足复产条件时可先开一批。改造限同配方、已解锁、现金足、无剩余预付且无欠薪| `formal_enterprise/market_production.rs:348–369,386–398`、`formal_ai/industry.rs:401–414`、`formal_enterprise/production_methods.rs:267–311`|
|破产|已登记、经营中且无在办案件。待付账单、改造违约、具名欠薪和到期非个人债务之和超过可用现金，须连续 30 日。续获周转贷或清偿可归零。同日去重，断日后重新从 1 起算。该路径每日执行，独立于 AI 错峰| `formal_step.rs:384,420,450`、`formal_finance/credit_world.rs:455–468,500–514`、`formal_finance/auction.rs:257–300,341–401`、`formal_finance/bankruptcy.rs:22–45`|
|拍卖与接管|挂牌次日可售。重置价的 50% 起，每 30 天下调 10 个百分点，最低 10%。个人或商企可竞价，法律允许时可国有收购。买方另注成交价的 1/10。无人出价可继续挂牌，流拍期间仍可逐日出售余料| `formal_finance/auction.rs:91–100,547–578,605–623,652–677`、`formal_finance/credit_liquidation.rs:33–45,76–106`|
|地区劳资危机|要求活跃地区工会及厂矿。近 7 日实付折合 8 小时工资低于当地最低口粮费，或激进度超过 5,450 基点。连续 3 日触发，恢复 7 日，冷却 30 日。近 7 日工时为零返回 None，低薪判断不会把它当零工资| `formal_dynamic_crises/labor.rs:23–49,69–81`、`formal_population/ethos.rs:17,94–101`、`formal_dynamic_crises/sensors.rs:160–181`、`formal_dynamic_crises.rs:47–51,276–307`、`formal_macro/local/background_wages.rs:137–170`|
|企业罢工|合法工会需过半签名，地下工会需至少 2/3。还看工资与篮价。产能为零、利润过低或罢工金不足均可提前退出| `formal_organization_registration/unions.rs:157–165,335–378`|

**P1　存料与改造互相阻塞。** `formal_enterprise/settlement.rs:436–442` 仅在生产时扣厂内预付。若原料甲已有预付、乙持续缺货，整批无法生产，甲不会消耗。`formal_enterprise/production_methods.rs:267–311` 又要求改造前清空预付。若无到期债务，就没有破产倒计时。`formal_finance/credit_liquidation.rs:33–45,76–106` 的有偿售料出口要求已进入清算或关闭。由此可能滞留的是已购原料和预付款，未发现空厂持续扣当日矿产或劳动额度的证据。乙恢复供应、进入清算均可打破循环。建议允许长期闲置厂按现有有偿售料规则释放无匹配投入，到账后再评估改造。

**P2　长期无工时会丢失工资信号。** 近 7 日无工时的地区不能通过低工资这条分支触发危机，仍可能经激进度分支触发。建议分别记录停工、失业、工资不可观察和低薪，避免把没有观测值解释成工资正常。

### 工资与购买力

`formal_wages.rs:355–381` 按到期工资从雇主可用资金向具名个人账户转款。`formal_work.rs:175–177` 配置拒工阈值。背景工资另走生产市场结算，工厂与作坊分别归集工时和应计金额。五阶人口份额乘 1.30、0.55、1.55、0.35、1 后归一分配，受收银台可付资金和扣税约束。消费最终使用钱包可用余额。

依据为 `formal_enterprise/market_production.rs:898–909,969–974`、`formal_macro/local.rs:54–67,1863–1895,2513–2526,2566–2602,2754–2770`。可以确认市场内存在阶层分配链。未据此证明跨区劳动者均在居住地收到工资，也没有证据证明普遍存在 A 地支付、B 地无偿扣货。跨区实际分布待实机核验。

**应计工资不会全部在当天变成购买力。** `formal_enterprise/settlement.rs:239–241,286–292,488–495` 按 plant.labor_pool 统计劳动，按 center 记账。每市场五个阶层各有 unpaid_income。先取 max(上期未付 − 本次生产者到账, 0)，加本期应计，日末再扣实付零售回款。分币以下留存。无企业发票时按预算与到期额的较小值支付，有企业发票且预算不足会报错。零售净收款为零时可不发生本轮零售分账。见 `formal_macro/local.rs:1144–1149,1184–1194,1863–1895,2513–2527,2586–2604,2642,2752`、`formal_ledger/producer_clearing.rs:309–360`。

**P1　市场欠付与企业破产指标存在口径差。** 背景未付收入可跨日留存，`formal_finance/auction.rs:268–272` 计入的是具名欠薪。市场欠付不自动成为某家工厂的到期工资债务。若居民钱包不足，消费及零售回流都会受限。是否已经形成持续收缩待实机核验。建议保留工资来源和支付主体，区分市场待清算、已确认企业欠薪和零售回款，防止重复计债。

## 4　日结顺序与错峰

### 主日结先后手

`formal_step.rs:369–396` 跨日会经过下一午夜。下表按调用顺序排列，包含被主循环调用的函数体，文件行号不按数字顺序递增。

|顺序|实际处理|关键影响|源码|
|---|---|---|---|
|1|到期工资、柜台单、组织事务、官员补助、具名居民生活|具名订单先看当时货架，尚未收到午夜到货| `formal_step.rs:578–600`|
|2|午夜到货及收款、到港税、矿班准备、短驳卸货和发货、进口询价|工厂能用已卸货，不能用稍后才产出的普通批次| `formal_step.rs:660–684`|
|3|资产折旧和工厂排班、一般居民所在市场生产与消费、经济人口|先工业，再本地作坊和一般家庭购买，最后更新人口| `formal_step.rs:687–695`、`formal_ai/asset_depreciation.rs:86–138`|
|4|换日、改装和生产方法处理|不会倒回这一轮重新生产| `formal_step.rs:711–716`|
|5|海军、跨区订单、套利与常线、关税、施工、AI 与国内税、政府债、私贷、票据|到期私贷处理前尝试提款。当日市场零售已完成，尚在途的货款仍不能使用| `formal_step.rs:426–451`、`formal_finance.rs:772–810`、`formal_finance/credit_world.rs:455–507`|
|6|发展、迁徙、家庭计划、组织雇用、市政、外交、陆军、危机、贸易日结、旧凭据清理|清理旧凭据不等于这时才收销售款| `formal_step.rs:453–483,497–499`、`formal_freight.rs:231–246,258–259`|

### 三处先后手差异

**P1　旧货能预留，当班新增可能留不到次晨。** `formal_enterprise/settlement.rs:141–151,173–203,387–412,436–442,464–499` 同一晨盘先测算，再拨款实做。测算不互扣，实做时竞争库存和劳力。缺工盈利厂优先，其余按原序。`formal_enterprise/market_production.rs:616–620,784–823,944–995` 先用自储和预付，再用已到货架。产出先写 industrial_output_milli，排在后面的企业也不能在同一班直接用新产的加工料。

`formal_macro/local.rs:1249–1253,1657–1686,1795–1833,1915–1938,2460–2480` 先把不走短驳的工业成品上架，已有物料可为有支付能力的下批订单预留。随后作坊、农矿生产，一般家庭再付款。若原来空架，每晚新增加工料不足一整批且被零售买光，次晨仍可连续缺料。建议按已担保缺口从新增量补足预留，并设基本生活保障量。实际连续天数待实机核验。

**直供例外。** `formal_enterprise/market_production.rs:831–887,940–952` 正常为零批、已有资金和委托、未遭拒绝的非矿厂，可对能由本地一产补齐的投入试做一批。还须有资源、工时、现金和利润或指令，启用短驳后受厂区限制。首轮 last_settlement_hour = 0 不走该路径。加工料不能靠此补齐。短驳一产先入产地账，若 D 日在发运阶段之后产出，最早 D+1 发、D+2 到。见 `formal_macro/short_legs.rs:28,107–119,157–158`。

**P2　同一时间到货，具名订单可能先失败。** `formal_counter.rs:477–499,502–535,540–566` 的柜台订单在前日形成。工时不足首日可等待，但工时足而无货或超限会解冻。个人先消耗自有和共享存粮，再现场补购。`formal_livelihood.rs:398–442`、`formal_step.rs:585,600,668,691` 显示具名消费早于午夜进货，一般家庭晚于进货。若希望两者都能买到同刻抵达的货物，先投递或只对无货订单在入仓后复试一次，避免重复扣款。

**税息与货款。** 自筹班次即付料薪并挂应收，补贴及净发票另走。旧应收和溢价工资先结。零售计 2% 佣金，付单及日终收入入账早于后续税息。应收不等于现金。未发现普遍先扣当天利息再记当天已收零售款。见 `formal_enterprise/market_production.rs:898–935,967–974`、`formal_enterprise/settlement.rs:502–505`、`formal_ledger/producer_clearing.rs:124–139`、`formal_macro/local.rs:1121–1155,1184–1197,1318–1340,1863–1895,1912–1915,1999–2032`。

### 7 档、28 档和月界

|模块|时钟与条件|结论及定位|
|---|---|---|
|AI 税区、企业、工厂和集团|固定名册索引对 28 取余，按 (day−1) % 28 轮值。工厂及集团第 28 日前返回，首次完整覆盖为 D28 至 D55。待购机单可逐日复议|按绝对日推进，无自然月重置。开局要等 28 至 55 日才完成首轮工厂复核。见 `formal_ai.rs:60–63,147–160,222–225,263–307`、`formal_ai/industry.rs:305–333`|
|商户和外交|商户第 7 日起增加偏移 7、14、21 的三次检查，仅覆盖非负盈利且自筹建设，正班才全决策。外交也为 28 档|不能将每周检查等同于完整决策。见 `formal_ai.rs:263–307`、`formal_ai/diplomacy.rs:253–264`|
|战时军队及承运人|稳定键对 7 取余。运力建设第 7 日开始，七档日名额依次 3、3、2、2、2、2、2|**P2** 先 take(quota) 后去重与试付。队首反复被拒或同业主重复时，固定排位可耗尽名额。建议只计实际受理且轮转起点。见 `formal_ai/autonomy.rs:12–15,30–59,95–112,130–149`|
|地域风气|每 30 个模拟日头两日为空，D3 至 D30 依次处理槽 0 至 27。D31、D32 空，D33 处理下一轮槽 0。完成游标存档，旧档补已过槽|未见正常月界跳过第 27 槽。见 `formal_step.rs:453`、`formal_bootstrap/economic_population.rs:245–257,273–276`、`formal_population.rs:212–213`、`formal_population/ethos.rs:314–320,377–409`|
|分红等审查|D14 起每 7 日同日集中|仍有集中日，不宜将峰值归因于漏档。见 `formal_enterprise/settlement.rs:166,257–260`、`formal_enterprise/private_distribution.rs:10–14`|

**国内税采用轮值日销售额。** `formal_ledger/producer_clearing.rs:29–36,141–164` 仅记录零售回款和 factory-spot-inputs，分钟变化清前值，核税要求 sales_at 等于当日午夜。`formal_ai.rs:147–160,222–243`、`formal_finance.rs:1136–1184` 每 28 日取轮值时点的 gross，扣除优先收入，未合计其他 27 日。`formal_bootstrap/economic_population.rs:109` 的预期日率也除以 28。若某区销售集中在非轮值日，计税样本可能长期偏低。源码支持单日抽样口径，未证实跨月漏算。若目标改为按全期营业额征收，应同时改实际税基、预留和预期日率。

**迁徙和空池。** `formal_step.rs:454`、`formal_migration.rs:6–13,802–830,846–869` 的常规迁徙为 30 槽。饥荒、争议、负担及社群压力另按 7 槽筛选，重合只处理一次，在途不重派。`formal_population/native.rs:310`、`formal_bootstrap/economic_population.rs:273–296` 的地域风气只更新有人的池，空池或当日无市场绑定的池不追补该轮。`formal_macro/purchase_budget.rs:99–146` 的现金配额已有轮转，不能由此推出运输排位也会轮转。

## 5　议会、战争、占领和海运

### 否决预算后仍有行政路径，但相同议案可能反复失败

**P1　税案不根据上次否决缩步。** `org_core/parliament.rs:70–82` 加权居民、机构和政府意见，再扣政策负担。`formal_finance/parliament.rs:58–61` 要求支持度严格大于 5,000。`formal_finance.rs:666–672` 先表决再写税率，否决保留原税制。`formal_ai/government.rs:243–275` 每次最多调整内税 10 基点、进口税 100 基点，收到 Veto 后继续其他事务。战债被否时可退回可用现金，见同文件 158–173 行。常规复核见 `formal_ai.rs:62,243,268–272`。

若下一轮财政目标和表决条件不变，四周后可能重提同样幅度。未发现必然停止征税或整个财政系统停摆的分支。建议记录被否幅度及原因，在下轮将改变量减半，仍由原表决流程决定。

### 和约后仍可能保留的状态

|状态|源码触发链和后果|最小处理|
|---|---|---|
|**P1　未割让占领区**|战果写入 Occupied。和约中的空割让返回 None，非空才走 Transfer 并清除对应占领。没有活跃敌人后勤务跳过，但占领标记仍影响征募和税收。AI 常规和约恰好使用空割让。另行领土指令要求控制权等条件。未见统一还管。见 `administrative.rs:705–715,1031–1040`、`formal_organization_diplomacy.rs:194–208,922–965`、`formal_army/occupation.rs:165–168`、`formal_organization_registration/territory.rs:214–228,518–531,554`、`formal_ai/diplomacy.rs:89–109`|按和约双方枚举占领区，先落割让，再处理未割让区的法理归属、合法驻留与第三方战争。同步控制权、驻军任务、征税和征募|
|**P1　直接缔和后战俘回填已复员建制**|允许非和平状态直接缔和。先复员，再遣俘。符合资格的陆军先释放现役和伤员、归还装备并保留零兵力建制。遣俘只检查建制是否存续可用，可将人员填回现役或伤员。未见次日统一再次复员。见 `formal_organization_diplomacy.rs:324–331,964–965`、`formal_army/exhaustion.rs:65–83,94–121,141–155`、`formal_army/organization.rs:51–53`、`formal_army/occupation.rs:65–111`|先遣俘后复员，或向已复员队伍返还人员时直接解除服役预留。其他战争仍在继续时保留原资格判断|
|**P1　被俘登陆部队不在普通俘虏营中**|撤离失败的整支部队可进入 Captured 或 Interned，不再可用于陆战。普通遣俘按战俘营键查找，未覆盖按 detained_by 记录的整支部队。正常返航抵港才有复员调用。见 `formal_navy/landing.rs:63–70,289–318,447–465`、`formal_army/occupation.rs:67–75`、`formal_organization_diplomacy.rs:964–965`|按扣留方与原属方处理双边被俘部队，安排返航或就地遣返。第三方中立扣留另按释放资格处理|
|**P2　封锁目标与实际封锁分离**|和约清旧 Blockade。非战争时舰队封锁失效并重算滞留运输。未见永久和平统一清空舰队 blockade_target，原海区再战可能复用。Embargo 只有附带复商时才撤，航路自身还须开放。见 `formal_organization_diplomacy.rs:320–336,753–760,947–965`、`formal_navy.rs:372–374,454–463,527–536`、`formal_trade/bilateral_rules.rs:322–337`|永久和平清除失效的舰队命令。分别显示航路关闭、禁运和武力封锁，不能仅看贸易量判断封锁|
|断缆|故障可绕邮路。断满 1 日、首航段可用、港区有承运人和时薪、可动用 8 工时、资金足，并有钢 500、铜 250、橡胶 120、煤 1,000 毫单位才维修。未找到 record_civil_wire_outage 的正式战损调用。见 `formal_telegraph/subsea_cable.rs:45–50,75–95,99–158`、`formal_finance/corridor_works.rs:198`|和约不会直接修好电缆。战时自动断缆是否可达待实机核验。记录断缆来源和缺失的维修条件|
|特许与军用通行|宣战清空口岸特许。复商或最惠国条款不重授历史特许。军用租界宿主通行按战争状态切换，显式释放才删除登记。线路工程限制战争期间新准入，未找到通用战后运营权回转。见 `formal_organization_diplomacy.rs:290–296,309–336`、`formal_freight.rs:2152–2178`、`administrative.rs:1025–1027`、`formal_organization_registration.rs:250–261`、`formal_finance/corridor_works.rs:84,113,163–167`|区分条约废止、临时接管和产权转移。只恢复和约明确约定的权利。个别线路战后残留待实机核验|

**适用范围。** `formal_ai/diplomacy.rs:89–109` 的默认 AI 先停战，至少隔一轮 28 日审议才提和约。此时普通双边战俘往往已在停战时遣返。直接缔和的回填问题不能外推到全部 AI 战争。战后未还管也不能直接推定战时驻军仍执行占领勤务。

### 关税质押与停兑

`formal_finance/sovereign_spread.rs:62–73,87–100`、`formal_finance.rs:805–875,1387–1395` 在战争或缺失关系时拦截新的关税留存。停战后只要仍欠款且有新税，留存可恢复。既有质押和普通偿债没有同样的敌我过滤，战中仍可能付款。这是新收款与存量处置的规则差异，不能据此认定资金消失。

**P2　还清债务与释放质押名额时点不同。** `formal_finance.rs:567–586` 把解约与回执归档绑定。7 日保留期内或争议未决时，已清偿合同仍可能占用该国唯一质押位置。建议无剩余债务、held 为零且无未决权益时立即释放业务名额，独立保留历史凭据。

`formal_currency/banknotes.rs:32,243–258`、`formal_currency/banknotes/world.rs:72–131,228–258,303–319`、`formal_step.rs:448–451` 对战争停兑有日结恢复路径。战争原因消失、无其他危机且没有负债或金覆盖率至少 40% 时可恢复。违约或挤兑仍可阻止恢复。非战争停兑的 AI 还需至少 7 天并检查人物缓冲，玩家路径需手动处理。

## 6　逻辑缺陷 Top 10

按阻断程度、触发范围和自恢复条件排序。前两项涉及存档恢复，其余为可持续失衡。P2 边界项列在对应章节。表内路径相对仓库根目录。

|序号|级别|触发条件与后果|文件与行号|最小修复|
|---:|---|---|---|---|
|1|P0|个人贷款结清，无争议且末笔超过 7 天，人物键进入仅接受企业站点的历史记录。两项差额都可正常，读档仍被拒| `rust/strategic-host/src/formal_finance/personal_market.rs:96–128,137–174`、`rust/strategic-host/src/formal_finance/private_credit.rs:368–385`、`rust/strategic-host/src/formal_finance/credit_validation.rs:93–99`|区分人物与企业历史借款人，按类型核验并兼容旧档|
|2|P0|普通贷款和承兑贴现同编号，普通贷款先结清。折叠删掉仍有效的垫款回执，信用差增加并可阻断恢复| `rust/strategic-host/src/formal_finance/private_credit.rs:368–385,565–570`、`rust/strategic-host/src/formal_finance/institution_clearing.rs:39–48,117–124,237–239`、`rust/strategic-host/src/formal_freight.rs:258–259`|先保护活跃引用，按合同类别和编号结转。旧同名组暂缓删除|
|3|P1|同中心多厂求购同料，数量相加、限价取低。到岸价介于两份上限之间时，高价厂本可接受的单也失败| `rust/strategic-host/src/formal_enterprise/market_production.rs:784–823`、`rust/strategic-host/src/formal_bootstrap/bulk_trade.rs:1105–1126,1274–1279`|拆成价量档，按买方支付能力逐笔扣共享预算|
|4|P1|短驳受阻、产地有产量但中心未入仓。产量先冲减长期进口缺口，替代询价可能消失| `rust/strategic-host/src/formal_macro/local.rs:1657–1669,2460–2480`、`rust/strategic-host/src/formal_bootstrap/administration/markets.rs:964–984`、`rust/strategic-host/src/formal_bootstrap/bulk_trade.rs:1100–1105,1142–1144`|分开产地生产、已发在途、中心入仓，仅按可交付量抵缺口|
|5|P1|缺互补料停工，剩余预付料不能消耗又阻止改造。无到期欠款，无法走破产售料| `rust/strategic-host/src/formal_enterprise/settlement.rs:436–442`、`rust/strategic-host/src/formal_enterprise/production_methods.rs:267–311`、`rust/strategic-host/src/formal_finance/credit_liquidation.rs:33–45,76–106`|闲置厂可有偿售出余料，冲销对应预付，再审改造|
|6|P1|普通前向订单先只保留一家，实算运保、鲜损或排期失败后不再询下一家，次日可能重复| `rust/strategic-host/src/formal_bootstrap/bulk_trade.rs:170–250,656–715,1243–1290`|保留可执行备选，按到岸价重试，首次成功即按目标去重|
|7|P1|清算银行持有持续展期的线路债等未清敞口。即使有现款，存户可提额也为零| `rust/strategic-host/src/formal_finance/bankruptcy.rs:253–314`、`rust/strategic-host/src/formal_finance/private_credit.rs:498–516`、`rust/strategic-host/src/formal_finance.rs:298–328,866–868`|按顺位先分无争议现金，保留债权与迟到回收分配|
|8|P1|空割让和约没有对其他占领区统一还管。勤务停止，原占领标记仍可影响税收和征募| `rust/strategic-host/src/formal_organization_diplomacy.rs:194–208,922–965`、`rust/strategic-host/src/formal_army/occupation.rs:165–168`、`rust/strategic-host/src/administrative.rs:1031–1040`|逐区处理未割让控制权，排除第三方战争和合法驻留|
|9|P1|登陆军整支被扣，双边和约按战俘营处置时未覆盖被扣部队，可能长期无法归队| `rust/strategic-host/src/formal_navy/landing.rs:63–70,289–318,447–465`、`rust/strategic-host/src/formal_army/occupation.rs:67–75`|按原属与扣留方处理被俘单位，第三方扣留单独判定|
|10|P1|零售余量大于 0 但不足 0.001 单位。买不到整份，又未触发空架确认，无其他价格信号时持续保价| `rust/strategic-host/src/formal_macro/local.rs:1902–1910,2627–2640,2722–2746,2797–2828`、`rust/strategic-host/src/formal_macro/warehouse.rs:208–219`|判空与零售使用相同可售单位，保留实物尾数|
