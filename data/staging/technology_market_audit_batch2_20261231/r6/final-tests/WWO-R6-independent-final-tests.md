# R6 最终定向测试独立复签

固定AB补丁SHA256 6bb7a615f926970bac59814604cab0940bd4180fc8a8dff7a2ae70cf6b5350a6；A 33d0b96fb7e553add837191db7f9c3ce9e1bf5c6b7e7fb73ee60bba6610ca301；B增量 a2ae4d224a7a731863d19bfb098b6a476cb56baf49ba301844a33235729e3079。独立核对冻结件、实际observer源以及真实测试日志，不另跑测试、不动代码。

| 定向用例 | 结果 |
|---|---|
| r6_nonstorable_services_start_without_inventory | PASS |
| r6_four_dedicated_recipes_cannot_run_anonymously | PASS |
| r6_opening_does_not_plan_a_missing_oil_refinery | PASS |
| r6_service_opening_versions_keep_native_delta_stock | PASS |
| historical_opening_refinery_uses_every_input_and_accounts_for_both_outputs | PASS |
| p72_commissions_net_spot_and_prepaid_lots_survive_a_recipe_change | PASS |

前四函数在实际observer中与冻结AB函数文本逐字相同，assert文本出现6/8/4/6次；两既有正控函数同原基线文本逐字相同，assert出现6/10次。未删弱断言，未将失败作为跳过。第四测试明确重建BatchX、LocalServiceStockV2、IndustrialAdmissionV3的neutral opening，检验相应货运库存和确定性；新代native WWOB写读往返。实际旧R4 D2原档的字节完全相同证据已见独立实测签收，不依赖人工制造的旧档。

日志原件 SHA256：
- 四项 f523cd283db308c34a60920c07eae994f5620ba1e2010efa1155103625e0f1e5，编译11m52s，四测673.12s，4 passed、0 failed、0 ignored、1712 filtered。
- 既有炼厂正控 1cd556d7963b1159bb27537c24a4df864af2b39993d020b0cd115d20c76c1680，1 passed、0 failed、1715 filtered、95.19s。
- 既有预付库存/转产正控 a9f3455c2dc8b261bef25a336999884da997aaf89ee3d03e87013a369d4b1dbe，1 passed、0 failed、1715 filtered、98.57s。

最终低内存构建克服之前SIGKILL，6项定向测试均实际通过。日志17个编译警告为既有org_v2 deprecated；另有Cargo全局缓存数据库/盘空间提示，未阻止成功完成，不能报告零警告。不是全仓1716个测试通过。

最终结论：补齐R6独立实测报告之前列明的单元测试未通过项，改为6/6定向通过。A独立候选应保留，AB联合测试不等于A单独部署的批准；B有效阻断非法匿名工业但七日实测极严重供给断崖，不合入正式主线。不得以测试通过掩盖宏观经济后果；原有未逐笔验证旧订单等风险保留。未新增模拟或代码。
