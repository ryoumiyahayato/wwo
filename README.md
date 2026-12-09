# WWO 功能备忘录

按**人物能做什么、代码在哪、做完改变什么**查阅。八个系统是索引，六条机制是跨系统的运行链，不是一一对应的完成清单。这里不放截图、规划或更新沿革。

核对基准：GitHub [`main` 源码](https://github.com/ryoumiyahayato/wwo/tree/702a4ab123fe4e773580d8b147636feb7c30143c)。**窗口入口**指能从正式客户端代码追到操作，不表示本轮重跑过；**模拟接入**指已接入正式时钟、世界状态或正式命令接口，不等于普通开局能操作。对只查到其中一段的链，不把整条标成已验证。本机未推送的改动不计入本表。

## 八个系统怎么查

| 系统 | 代码入口 | 这个入口管什么 |
| --- | --- | --- |
| 地图与物理世界 | [资源地理](rust/strategic-host/src/resource_geography.rs)、[专题图层](rust/strategic-host/src/thematic_overlays.rs) | 地点、区域和年份对应哪些资源；把区划状态变成可查看的图层、图例和提示。图层负责显示，不是库存或所有权账本。 |
| 交通 | [路网](rust/strategic-host/src/transport/)、[人物出行](rust/strategic-host/src/formal_travel_live.rs)、[货运](rust/strategic-host/src/formal_freight.rs) | 人物的当前位置、车票和通勤，货批的报价、发运、到货和出售。人物与货物分别结算，走同一个交通系统。 |
| 人物 | [人物状态](rust/strategic-host/src/formal_character.rs)、[客户端操作](rust/strategic-host/src/native_start.rs) | 人物是谁、在哪、能读什么、能做什么；班次、购物、出行和组织操作由人物发起，不因打开国家图层就获得国家权限。 |
| 人口与家庭 | [人口账本](rust/strategic-host/src/formal_population.rs)、[家庭](rust/strategic-host/src/formal_household.rs)、[生计](rust/strategic-host/src/formal_livelihood.rs) | 地区人口、统计分组，与有名人物的家庭、口粮和消费记录分开。家庭代码有邀请、接受、离开和口粮供给关系，不把人口表当作家庭名册。 |
| 市场与经济 | [报价与流量](rust/strategic-host/src/formal_economy_read.rs)、[交易账本](rust/strategic-host/src/formal_ledger.rs)、[企业生产](rust/strategic-host/src/formal_enterprise.rs) | 哪儿有什么报价，交易落到哪几个账户，企业有多少库存、是否生产及货物怎么进入市场。 |
| 组织与政治 | [组织活动](rust/strategic-host/src/formal_organization_activity.rs)、[组织窗口](rust/strategic-host/src/native_start/organizations.rs)、[政体](rust/strategic-host/src/formal_regime.rs) | 区分成员、经理、任职者和组织本身。企业、社团与政府都有各自可做的操作；同一人物的权限随身份与任职而变。 |
| 科技 | [研发](rust/strategic-host/src/formal_tech.rs) | 研究属于组织，受资格与资金约束。`switch_research` 切换项目，`settle_research_day` 推进日结，成果可作用到相应系统，如刷新交通能力。这里确认的是组织研发接线，不是普通人物自带科技树。 |
| 军事 | [陆地交战状态](rust/strategic-host/src/formal_battle.rs)、[舰队与港口](rust/strategic-host/src/formal_navy.rs) | 地图格中的陆战记录、舰队和港口登记，以及它们与正式世界的接点。战场演习、正式世界状态和完整玩家战役是三件事。 |

应用层不另算一个世界系统：[正式会话](rust/strategic-host/src/native_start.rs)接窗口输入、按权限提交操作并刷新视图；[日结](rust/strategic-host/src/formal_step.rs)推进世界；[原生存档](rust/strategic-host/src/formal_save_native.rs)保存和恢复世界状态。遇到“后端有，但我点不到”，先查会话和界面是否接了对应命令。

## 六条跨系统机制

### 1. 工资、购买与口粮｜市场 × 人物 × 家庭

- **窗口入口：**人物接工、登记班次，取得工资后可买面包。能查的是工资记录、现金和口粮库存，不是一个抽象的“经济值”。
- **在代码里：**[日结](rust/strategic-host/src/formal_step.rs)先登记并结算工资，再走企业、柜台订单和人物生计；[`buy_from_market`、`cash_conservation`](rust/strategic-host/src/formal_ledger.rs)分别做付款和现金核算；[`consume`](rust/strategic-host/src/formal_stock.rs)按已入库的批次扣除消费。
- **边界：**现金守恒是账本核算；口粮有生产、购买、消耗。不能把“每笔食物有去向”说成“世界食物总量恒定”。

### 2. 信贷、破产与接管｜市场 × 企业 × 组织

- **模拟接入：**[日结](rust/strategic-host/src/formal_step.rs)调用 `service_private_credit`；[信贷状态](rust/strategic-host/src/formal_finance/private_credit.rs)记录银行、贷款、到期与企业状态；[`open_insolvencies`、`distribute_estate`](rust/strategic-host/src/formal_finance/bankruptcy.rs)开立破产案并分配清算资产。
- **操作和结果：**正式[财务命令](rust/strategic-host/src/formal_finance/credit_orders.rs)可提交接管，[`acquire_insolvent_enterprise`](rust/strategic-host/src/formal_finance/credit_world.rs)核验接盘资格和经营现金，付款后更换经营主体，并发布易主消息。不是任意买公司；普通开局能否走完整条链，本轮未重跑。

### 3. 人进入组织后，身份改变能做的事｜人物 × 组织

- **窗口入口：**[组织页面](rust/strategic-host/src/native_start/organizations.rs)能查成员及关系。满足条件时可以申请入会、退会、请人介绍工作；具备经营权限才开放相应的增资、开停业或货运操作。
- **作用：**[`request_job_referral`、`settle_organization_activity`](rust/strategic-host/src/formal_organization_activity.rs)把人物的介绍关系、岗位和经营动作落实到世界，而非只改对话文本。可串起一条人物流程：找联系人 → 获得工作介绍 → 签约与结算。

### 4. 制度条文、实际权力与继承｜组织 × 政治 × 人物

- **正式接口：**[议案](rust/strategic-host/src/formal_regime/governance/motions.rs)分别处理提议、投票和生效；[权力挑战](rust/strategic-host/src/formal_regime/conflict.rs)分别处理发起、背书和结果；[遗嘱接续](rust/strategic-host/src/formal_regime/succession.rs)记录继承人、接续历史与政治遗产，并接入[日结](rust/strategic-host/src/formal_step.rs)。
- **怎么读：**记清“谁以哪个职位行动、需谁支持、改变的是规则还是控制关系”。这是人物借组织行事，不等于玩家从开局就直接操纵一个国家。遗嘱接续也不是全部私人家产继承的同义词；未把整条政体链写成实机已通过。

### 5. 海陆状态与运输、生产接线｜军事 × 交通 × 组织

- **模拟接入：**[舰队业务](rust/strategic-host/src/formal_navy/operations.rs)接港口交易、燃料、建造、修理与日推进；[海陆交接](rust/strategic-host/src/formal_navy/landing.rs)记录装载和预订状态，并接[陆战记录](rust/strategic-host/src/formal_battle.rs)；[经济读取](rust/strategic-host/src/formal_economy_read.rs)能反映海路对货运的阻断。
- **边界：**可定位这些状态连接，不把它写成完整的海陆玩家战役。正式窗口里见过的装甲演习，与“军工生产 → 运力 → 海陆交接 → 战后经济”的完整链，不共用一条验收结论。

### 6. 世界状态触发危机，电讯把消息送出来｜跨系统

- **模拟接入：**[危机探测](rust/strategic-host/src/formal_dynamic_crises/sensors.rs)读取世界指标，[危机规则](rust/strategic-host/src/formal_dynamic_crises.rs)生成与推进事件，[电讯来源](rust/strategic-host/src/formal_telegraph/sources.rs)将危机等事件发布为可查信息。[危机响应](rust/strategic-host/src/formal_dynamic_crises/ui_options.rs)另查人物能否提交选项，不是收到电讯就获得决定权。
- **AI 怎么接：**[`review_ai_day`](rust/strategic-host/src/formal_ai.rs)是正式时钟上的自主评估；[政府 AI](rust/strategic-host/src/formal_ai/government.rs)可读取饥荒等状态，影响政策选择。**电讯是信息记录，危机是状态，AI 是决策者**。不能把三者合写成“读了电报就会行动”。

## 怎么维护这份备忘录

功能改了，直接更新对应条目。补记**谁能操作 → 从哪打开或调用 → 有什么条件 → 哪份状态真的变了**。若只接进模拟，就记模拟入口；确认过正式窗口操作，再补对应入口与实跑版本。没跑过的一段别补成完成。开发过程留给 Git 历史，构建和资源见[构建与恢复](docs/BUILD_AND_RECOVERY.md)。
