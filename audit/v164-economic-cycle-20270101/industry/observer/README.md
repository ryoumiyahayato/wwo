# V164 经济观察器

本次入口为 `rust/strategic-host/src/bin/wwo-cycle-observer.rs`。用独立验收树和 `cycle-observer` 功能。这里的旧版 `observer.rs` 和两份补丁只保留云端交接原文，当前入口不再应用它们。观察功能不进入正式发布。

## 采样时点

`wwo-cycle-observer DATA EMPTY_OUTPUT LAST_DAY QUICK_JSON [NATIVE_SLOT]`。法国普通人物配置由正式桌面入口读取。首轮从 D0 自然推进。续算仅接同组同版午夜档。两组均使用相同资源、开局条件及正常 60 分钟推进。记录 UTF-8 标准错误到各自的 `run.stderr`。程序先写原生 `dN.wwob`，再读取日末 `dN.json`。重读起点没有新一天的派工记录。

在上级目录对每组运行 `python observation.py RUN RUN/run.stderr OUT --last 2`。双组比较用 `python series.py A OUT --candidate B --days 2`。七日对照把 2 改为 7。续算时按组、按时间读取同一条轨迹，每日仅使用一次派工及产出流水。原档逐厂转换仍用 `transitions.py`。只有相同开局、相同轨迹的逐厂记录才可补入名册和实物行。

## 派工与实产

- `CYCLE_DEMAND` 记录实际派工时各产出品的订单，排除预报价。开局免委托时 `commission` 为空。门槛是整批余量的 2.5%，至少 1 milli。联产品按厂取最大可委托批数。
- `raw_orders` 为周转、未满足订单、待购资产量之和。`shift_shelf_credit` 恢复工坊缺口中已经抵扣的货架量。基线该项为规则实际采用的 0。候选从同一班次的工坊记录读取。`funded_exports` 指规则计入周转的出口量，基线含无价调拨。两侧均保留 `exports` 实物流量。
- `inventory` 是账面库存。`shelf` 是批发货架量。不可库存的服务不进入 `eligible`。工业缓冲品按六日国内周转设保护上限。`protected` 为实际受保护量。`available` 为可抵扣量。
- 一般缺口先加回工坊抵扣，再减可用库存。净出口询价只在国内缺口扣减库存后加回。所得 `before_prior` 再减前厂 `committed`。`generic_shortfall` 为引擎通用结果。`shortfall` 为实际线路结果。独立电路、专用矿场、联合蒸馏、设备采购、煤油补给、供给指令另列规则。不能把通用缺口当成这些专用规则的最终批数。
- `funded-demand-at-dispatch.csv` 保留全部派工行、停工主因及同时约束。`funded-demand-by-cause.csv` 按厂去重并区分上日开停。筛选 `reason=NoFundedDemand` 得缺有资金需求主因。其余行的零委托与其他主因并存。
- `CYCLE_OUTPUT` 只取实际入账的分厂商品量。产量按 SKU 自身单位的千分之一记录。联产品共用一次实际岗位、工时和工资。停工不沿用上次开工人数。`assigned_posts_by_trade` 的技能细分不另加到总岗。`occupational_review_positions` 是职业复核簿的在岗估计，首日初始化后按月复核。日实岗看 `on_shift_posts`。

## 收入、实付与结转

- 金额用生丁。`shift_payroll_quoted` 是实开班次工资报价。工资账按当日整数应付记账，含分币结转。`factory_payable`、`factory_paid` 分别为市场工厂应付、汇付加本日企业直付。直付只加一次。`factory_paid_arrears` 是实付中补发旧欠的部分。`factory_unpaid_today` 只含本日应付未付部分。
- `work_*` 覆盖农场、矿业、工坊及工厂，已经包含 `factory_*`。不计经营收益、无法分配到单一来源的混合分币。企业账户的 `direct_wages_posted` 可含多个经营地点，不能按厂重复加总。工时也按其来源分别读数。
- `class_income_close` 汇总日末各居民类账户的 `income`。正式购物使用钱包本期收入加上日结转。两组都在购物后从当日收入扣回上日结转，候选对应 formal_macro/local.rs 的 2956、3808、2998–3001 行。本日晚间到账记入本日收入，同时在 `closing_income` 保留给次日购物。存量现金已到账，次日只取该收入信号。候选对已经同步到现金的部分只确认收入。故不可把 `class_carry_for_next_checkout` 加回本日收入或现金。该列还含购物阶段收尾时到账的零售工资，不等同于本次修复补认的金额。基线遗漏的晚间入账不能用日末余额反推。`class_spending` 是实际购物支出。分品实物消费看 `household_use`，含已发口粮等来源，与现金支出分列。
- `output_by_sku.csv` 同时列日末库存和实际成交。成交金额、加权成交价和收盘价来自成交历史。居民加权参考价仅供对照。`dashboard_turnover_fr` 按前台全球商品表顺序，把每项成交生丁换算为法郎再求和。`freight_turnover_fr` 仅含有可运输质量的商品。已记录且无成交为零，缺记录留空。不用参考价乘成交量补空值。

## 授信、设备与技术

- `CYCLE_LOAN` 保留企业申请、目标、结果。只统计新申请。审批前置拒绝也有记录。企业授信与设备贷款分账，实际放款取贷款簿的签发日和本金。第七日的周度短缺登记不等同于申请或拒贷。设备货票状态看 `equipment`。改造合同剩余日数为零才算已安装。
- `plants[].technology.local_study` 按所有组织列出有日期的主题、累计次数、最近日期和凭证类别。`production_close` 表示当日通过该技术入口校验的末班及批数。`paid_commercial_shift` 另要求实际直薪。两项有交集。仅有技术凭证不能证明工艺已采用。实际应用比对 `current_method`、`operating_method`、当日实产批数及改造合同。收购企业另核 `operator`。
- `acquisitions.receipts` 是累计行动回执。原生同版存档若保留当班凭证，可按厂址与账户核对 `plant:{site}:{account}:{minute}`、`plant:{account}:{minute}` 和 `private-wage:{site}:{minute}`。日档结论没有记录具体命中哪张票，不能据此断言所有变化都来自带址票。原档的 `wwob_enterprises.py` 只读企业表，不含完整账本和技术凭证。
