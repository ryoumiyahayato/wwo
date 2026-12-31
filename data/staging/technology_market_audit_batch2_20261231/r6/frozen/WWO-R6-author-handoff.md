# WWO 第六轮修复候选｜代码作者交接
基线 1fb9b25582e199c4465a72a1f8d14010d72ba38a。冻结时尚未编译，运行者及审查者另交结果。没有碰正式 main、本机、原始观察器和前批分支。

|补丁|依赖|SHA-256|
|---|---|---|
|WWO-R6-A-service-stock.patch|原main|33d0b96fb7e553add837191db7f9c3ce9e1bf5c6b7e7fb73ee60bba6610ca301|
|WWO-R6-B-industrial-admission.patch|已应用A|a2ae4d224a7a731863d19bfb098b6a476cb56baf49ba301844a33235729e3079|
|WWO-R6-AB.patch|原main|6bb7a615f926970bac59814604cab0940bd4180fc8a8dff7a2ae70cf6b5350a6|

7文件，共+195/-15。静态 git apply --check A→B、主线→AB以及两片与组合各自反向适用性全部通过。补丁只修改正式 Rust 源码和新回归测试，不修改数据、旧断言、资金、历史年份、设备或商品定义。

## A 独立低风险
新开局所有 local_service 不能有公共仓期初存量，故货运服务148707.79百吨公里不再误记作库存。保留 electricity_service 零库存规则，发电、货运实际计量以及交易均不动。物理商品初始化公式不变。新开局保存头 LocalServiceStockV2 选择新锚。旧 Legacy、BatchX 档按原公式及原资源版重建，避免WWOB省略字段被新基线覆写。

## B 严格四匿名设施准入候选
只禁止经R4实证的四条专用工业工艺进入匿名背景生产：oil_refinery、chemical_works、blast_furnace、steelworks。登记在册且拥有基线/安装的工厂依原 formal_enterprise 路径生产。政府或同市场某厂掌握技术不等于新开一条无设备匿名线。不封原油、煤油、普通化工、生铁、钢的库存、购买和进口，不关闭现有历史厂。保留锯木、榨油、食品、棉纺、普通手工业和资源开采；不能因234个实产知识缺项就统一停产。玻璃/机械/铁路设备/热电等另需核对具体工艺、产能及传统替代路径，本候选不擅自扩大禁令。
1. formal_macro/local.rs 单一 anonymous_workshop_recipe 谓词，完整工序表还是保留，避免历史工资验证失效、矿采资源/正式企业资料改变，或落入fallback成为无工艺资源。LocalMarket::settle 每日选出有效匿名表，统一用于预测、produce 两趟领料、产物和 reserve_upstream_orders。旧档也执行同一准入，不继续无条件炼油。旧历史工资/产量/凭据保留。
2. price_workshop_shortages 用同一谓词，停止被禁匿名配方的投入短缺溢价，不改变合法正式订单与真实进口。现有库存的实际买卖无禁令。旧档聚合未结订单没有逐工序来源，不能按货品抹掉，下一日结清后由合法订单重建。
3. 新开局 IndustrialAdmissionV3：open_workshop_stocks 的 linked、联产 main_products 及上游反推都过滤；保护开业认购厂输入、实付款、基本物资和目标库存天数。open_previous_harvest 也过滤投入估计。旧代开局锚仍全量重建，保留合法旧库存/认购回执。新代更正匿名反推：尼泊尔原油预计从1280.24落到通用2.857吨期初估计，但煤油合理初始消费储备保留，不能凭此宣称实测已成功。
4. 正式 opening_recipes、process_industrial_shift、设备/工资/资金规则不改，首次发明与安装资格需由独立科技重构接管。

## 定向回归
- r6_nonstorable_services_start_without_inventory：旧代货运库存正，新代所有本地服务0；物理品库存、初始产量/进口不变；两中心分配电/运0。
- r6_service_opening_versions_keep_native_delta_stock：旧/新指定开局代锚可复建；新世界通过正式native写/读保留0货运库存及snapshot。另需读取实际上一批旧WWOB，不伪造。
- r6_four_dedicated_recipes_cannot_run_anonymously：真实有效目录、充足投入/时长、积极价差和订单，匿名产量0，库存原油不动，无虚假炼油原料计划，传统面包正常产出；完整正式配方还在。
- r6_opening_does_not_plan_a_missing_oil_refinery：同地区篮子，legacy推算仓油，strict保留原油初始化量及正煤油仓，国家汇总不重复。
- 复用已有正式炼厂两产物、正式钢厂订购和真实旧WWOB，做相同世界7日对照。若失败保留报错，不放宽断言。

## 修改清单及回退
formal_bootstrap.rs/ opening.rs：新增开局代、按代选择库存估计；formal_macro.rs：有代初始化、服务回归；formal_macro/local.rs：匿名准入、库存反推、回归；formal_macro/local/seasonal.rs：旧粮仓反推过滤；formal_enterprise/market_production.rs：溢价准入；formal_save_io_tests.rs：native开局代恢复。
A/B可分，严格B若损害正常供应/生活必需品/资金就业属于独立候选，不直接部署。回退Git补丁先反向B，再反向A，保留原始存档和二进制；新代保存头不是旧程序理解的版本，不通过伪造删除标签来降级读取。真正历史设施与合法进口渠道完整后再决定部署。
