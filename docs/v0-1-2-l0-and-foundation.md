# v0.1.2 L0 与基础模块合流

基线 `bdfc293d3dd0b2ed236c3177f40100af11a0e3e8`。独立工作树分支 `integration/v0-1-2-l0-and-foundation`。轻量标签 `v0.1.2-l0-and-foundation`。

| 合入顺序 | 来源 | 来源提交 | 合并提交 | Rust 通过 | Python 通过 |
|---|---|---|---|---:|---:|
| 1 | [#483 开局预付库存](https://github.com/ryoumiyahayato/wwo/pull/483) | `632774fb8` | `297c4c7cb` | 3 | 21 |
| 2 | [#486 首批 14 城运输](https://github.com/ryoumiyahayato/wwo/pull/486) | `cfa4a7605` | `81b45932e` | 44 | 0 |
| 3 | [#484 主权财政与国债](https://github.com/ryoumiyahayato/wwo/pull/484) | `ffc4c5aaa` | `e1d0deb88` | 16 | 0 |
| 4 | [#485 工业上游瓶颈](https://github.com/ryoumiyahayato/wwo/pull/485) | `083d40d46` | `6a0f2b82b` | 13 | 0 |
| 5 | [#487 地块自然属性](https://github.com/ryoumiyahayato/wwo/pull/487) | `a8caac094` | `f4bcfe5bc` | 5 | 0 |
| 6 | [#488 矿藏与金银](https://github.com/ryoumiyahayato/wwo/pull/488) | `660bb32ec` | `ed63a980b` | 6 + 8 | 0 |
| 7 | [#489 四季与封冻](https://github.com/ryoumiyahayato/wwo/pull/489) | `f8ee6996b` | `465a06ecd` | 10 | 0 |

## 合并处理

七次合并保留来源历史。每次提交前均解决索引冲突。#483、#487、#488 自动合入。

- #486 与主线的开局和存档代码有 5 个文件冲突。新开局开放 14 城。旧版、3 城、14 城分别按各自市场地址重建企业认购、分仓和增量基准。商业增量档显式记录开局和市场归属，有报价时交叉核对首帧。V2 商业路径查询不派船、不记账。
- #484 和 #485 在同一位置追加模块。保留 `market_v2_bridge` 和两个新导出。两者均未接入主循环。#487 提供按行政区编号查询的自然属性表。
- #489 与 #488 在 `formal_macro/resources.rs` 合并地块上限。作物日结按收获期折算，开局选址用基础产能。矿藏按余量、品位和实际工时结算，海盐保留独立额度。

## 本地定向验收

使用 `rust/strategic-host/tools/wwo-cargo.ps1` 和共享 `D:\programs\WWO\.wwo-historical-population-v31-target`。`RAYON_NUM_THREADS=4`，各组串行，Rust 每组均为 `--test-threads=1`。

- 正式宿主 `check --lib` 通过。基线与合流版本各 21 条告警，项目和所在文件相同，新增 0 条。
- #483 `test_audit_wave1_a.py` 通过 21 项。市场守恒测试覆盖 151 个政体、244 个本地市场、8,722 个资源区。现金账差为 0。
- #486 按原 PR 的覆盖范围筛选。商业城市 4 项、市场守恒 1 项、运输 V2 17 项、海运往返 18 项、条约与封锁 2 项、运行时字段和离线索引 2 项。
- #488 正式原生档第 45 天重存、续跑至第 90 天均与对照文件逐字节一致。
- #489 的 10 项覆盖季节与通航、饥荒预警、跨日读档、库存和工时。#488 另有 8 项资源图层及面板测试。

合流代码 `465a06ecd` 与测试日期调整 `105f3ac10` 的原定向清单全部通过。Rust 105 次，Python 21 项。失败 0，忽略 0。#483、#486 分别运行了 `global_151_market_coverage_and_conservation`，Rust 去重后 104 项。

## 两轮只读审查及补验

首轮核对项目方向。第二轮检查旧档跨版本读取、市场归属、矿藏余额、工时扣减、港河封冻和预约恢复。均使用 xhigh。

首轮发现两项旧测试要求 1 月有主粮收成。经授权，测试中的作物日期统一从 1900 年 9 月 15 日起算。生产和灾情查询共用日期。偏移只在测试编译中启用，默认 0。世界时钟、运输和账务仍走原首日日结。

- `rural_market_population_audit` 通过。首次按名称筛选时还命中 `rural_market_population_audit_counts_only_settled_crossings`，通过，未计入原清单。
- `autonomous_cycle_technology_and_price_elasticity` 改期后首次复跑失败。柏林相同报价下，两组马铃薯产量为 50,630.001689 吨和 50,631.344996 吨。#488 让测绘和机床技术同时影响首日勘探用工。原测试清空对照组全部科技，改变了勘探条件。经授权，对照组仅保留各国开局已有的 `triangulation_mapping` 和 `machine_tools`。未授予新技术，未改动任何断言。使用 `--exact` 单独复跑该项，通过 1，失败 0，忽略 0。

三地同价时马铃薯和面包产量均与对照组相等。马铃薯报价从每吨 60 生丁升至 120 生丁，三地产量均增加。表中产量以吨计，四舍五入至小数点后六位。断言比较原值。

| 城市 | 原价 | 对照组原价 | 翻倍报价 |
|---|---:|---:|---:|
| 柏林 | 50,630.001689 | 50,630.001689 | 54,190.300737 |
| 东京 | 7,074.661922 | 7,074.661922 | 7,807.267151 |
| 纽约 | 4,251.906179 | 4,251.906179 | 4,692.205480 |

另有一处旧测试风险。`market_health_tests.rs` 的 `market_health_invariants_30_days` 固定要求 230 个本地市场。该常量早于 #478。本轮开局实测为 244 个。未运行这项 30 天测试，未修改其断言。

未运行全仓测试。未改动 `camera.rs`，未覆盖正式版 `wwo-map-lab.exe`。保留全部 7 条来源分支。

## 收口结论

两轮只读审查在本次范围内未发现尚未解决的合流回归。原清单 Rust 105 次、Python 21 项全部通过。另列农村市场、三洲价格弹性两项补验，均以原断言通过。最后一次调整仅影响价格弹性测试的对照组和输出说明，单独复跑该项。

以轻量标签 [`v0.1.2-l0-and-foundation`](https://github.com/ryoumiyahayato/wwo/tree/v0.1.2-l0-and-foundation) 标识本次 `main` 快进提交。#486 的 PR 目标为 `parts/commercial-nodes-wave1`，其来源提交已通过 `81b45932e` 合入本次主线。
