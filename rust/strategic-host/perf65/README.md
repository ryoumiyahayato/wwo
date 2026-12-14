# 正式地图连续 120 天性能与确定性

基线为 `origin/main` 的 `79742ce8`。计时提交为 `326b87bf`，仅加测试和分段计时。修复版本为 `f2a2c0e2`。三个进程均从 `british_isles_1900` 开局，读取同一套正式地图。开局有 9,058 个行政区、331 个本地市场和 460 家工厂。

原始输出见 [基线](baseline.txt)、[单线程](single.txt)、[默认多核](multi.txt) 和 [24 项局部测试](focused.txt)。[核心改动](core.diff) 来自 `git diff 326b87bf f2a2c0e2 -- src Cargo.toml`，依赖锁文件见提交。

## 计时

每次调用 `advance_migrated_domains(15)`。00:00 至 23:45 的 95 次墙钟耗时相加，23:45 至次日 00:00 单独计完整日结。每轮共 11,520 次。单位为毫秒。计时不含开局、快照、存读档、现金检查和日志输出。加速比按同一天两段耗时之和计算。

| 天 | 基线日内 | 基线日结 | 单线程日内 | 单线程日结 | 多核日内 | 多核日结 | 基线 / 多核 | 单线程 / 多核 |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 1.567 | 703.289 | 1.208 | 632.761 | 1.194 | 293.044 | 2.40× | 2.15× |
| 30 | 3354.064 | 1310.611 | 869.482 | 1319.834 | 383.736 | 832.914 | 3.83× | 1.80× |
| 60 | 3244.203 | 1340.829 | 616.529 | 1415.044 | 269.713 | 794.503 | 4.31× | 1.91× |
| 90 | 4270.972 | 1506.184 | 808.985 | 1507.697 | 354.378 | 965.619 | 4.38× | 1.76× |
| 120 | 9111.027 | 2459.673 | 1184.692 | 1647.340 | 578.423 | 1074.165 | 7.00× | 1.71× |

| 区间或统计量 | 基线 | 单线程 | 多核 | 基线 / 多核 | 单线程 / 多核 |
|---|---:|---:|---:|---:|---:|
| 120 天日内合计 | 461436.240 | 92890.225 | 41189.580 | 11.20× | 2.26× |
| 120 天日结合计 | 170687.500 | 169958.656 | 106005.516 | 1.61× | 1.60× |
| 120 天推进合计 | 632123.740 | 262848.882 | 147195.096 | 4.29× | 1.79× |
| 第 100–120 天合计 | 140327.392 | 54423.481 | 31219.221 | 4.49× | 1.74× |
| 第 100–120 天单日中位数 | 5663.641 | 2598.708 | 1471.551 | 3.85× | 1.77× |
| 第 100–120 天单日最大值 | 11570.700 | 3050.301 | 1670.170 | 6.93× | 1.83× |

120 天合计取进程内累计值。第 100–120 天统计基于日志逐日三位小数。机器为 i7-13700H，14 核、20 逻辑处理器。沿用仓库 test 配置，wwo-map-lab 的 opt-level 为 2。每种模式各连续运行一次，后台负载有变化，基线第 91–95 天和第 114–120 天波动较大。跨版本比值含负载差异，同版本比值单列。

## 热点前五名

按主线程两次计时标记之间的累计墙钟时间降序列出。每行均为毫秒。并行段包括等待和按序写回。原始输出保留所有分段。标记覆盖相邻准备工作，不能当作采样器测得的函数独占 CPU 时间。

| 天 | 版本 | 日内 95 次，毫秒 | 23:45 完整日结，毫秒 |
|---:|---|---|---|
| 1 | 基线 | refresh=1.353<br>settle_historical_events=0.103<br>boundary=0.039<br>settle_background_migrations=0.019<br>actions_territory=0.013 | dynamic_crisis_signals=270.945<br>dispatch=85.513<br>residents=55.457<br>match=54.659<br>settle_population_day=50.119 |
| 1 | 单线程 | refresh=1.029<br>settle_historical_events=0.084<br>boundary=0.039<br>settle_background_migrations=0.014<br>actions_territory=0.011 | dynamic_crisis_signals=241.158<br>dispatch=96.652<br>match=51.656<br>settle_population_day=46.044<br>residents=43.535 |
| 1 | 多核 | refresh=1.011<br>settle_historical_events=0.087<br>boundary=0.037<br>actions_territory=0.012<br>assess_arrivals=0.010 | dispatch=103.396<br>dynamic_crisis_signals=33.407<br>settle_population_day=26.574<br>residents=21.893<br>government_diplomacy=21.293 |
| 30 | 基线 | settle_freight=2267.709<br>refresh=782.638<br>settle_transport=206.458<br>transport.advance=82.065<br>settle_background_migrations=5.942 | dispatch=322.221<br>dynamic_crisis_signals=258.314<br>industrial_shifts=82.788<br>match=80.608<br>residents=66.794 |
| 30 | 单线程 | refresh=789.934<br>transport.advance=61.061<br>settle_transport=7.678<br>assess_arrivals=3.076<br>settle_background_migrations=2.838 | dispatch=381.872<br>dynamic_crisis_signals=241.945<br>match=109.610<br>industrial_shifts=88.315<br>policy_admin=59.438 |
| 30 | 多核 | refresh=272.352<br>transport.advance=85.662<br>settle_transport=10.267<br>assess_arrivals=4.116<br>settle_background_migrations=4.013 | dispatch=350.542<br>industrial_shifts=97.255<br>match=44.556<br>settle_population_day=32.477<br>dynamic_crisis_signals=29.069 |
| 60 | 基线 | settle_freight=2378.890<br>refresh=558.660<br>settle_transport=202.153<br>transport.advance=88.599<br>settle_background_migrations=6.265 | dispatch=361.665<br>dynamic_crisis_signals=256.812<br>match=90.109<br>sort=83.692<br>residents=74.328 |
| 60 | 单线程 | refresh=520.852<br>transport.advance=69.325<br>settle_freight=8.664<br>settle_transport=7.854<br>assess_arrivals=3.602 | dispatch=466.222<br>dynamic_crisis_signals=251.165<br>match=138.407<br>priorities=68.700<br>policy_admin=65.125 |
| 60 | 多核 | refresh=158.119<br>transport.advance=80.875<br>settle_freight=10.046<br>settle_transport=9.476<br>assess_arrivals=3.938 | dispatch=383.089<br>match=46.269<br>sort=33.461<br>settle_population_day=30.499<br>dynamic_crisis_signals=30.262 |
| 90 | 基线 | settle_freight=3010.487<br>refresh=808.839<br>settle_transport=295.891<br>transport.advance=127.549<br>settle_background_migrations=10.241 | dispatch=397.214<br>dynamic_crisis_signals=272.022<br>match=102.448<br>residents=83.637<br>sort=76.066 |
| 90 | 单线程 | refresh=705.659<br>transport.advance=78.065<br>settle_transport=9.615<br>settle_freight=5.648<br>assess_arrivals=3.709 | dispatch=529.002<br>dynamic_crisis_signals=242.033<br>match=158.248<br>priorities=63.448<br>policy_admin=63.022 |
| 90 | 多核 | refresh=231.256<br>transport.advance=94.503<br>settle_transport=10.553<br>settle_freight=6.280<br>assess_arrivals=4.197 | dispatch=465.332<br>match=115.891<br>dynamic_crisis_signals=33.035<br>settle_population_day=32.407<br>review_background_migration=31.290 |
| 120 | 基线 | settle_freight=6026.599<br>refresh=2173.293<br>settle_transport=555.575<br>transport.advance=271.342<br>settle_background_migrations=36.104 | dispatch=644.751<br>dynamic_crisis_signals=364.267<br>match=150.588<br>policy_admin=145.076<br>shift_labor=143.166 |
| 120 | 单线程 | refresh=1076.061<br>transport.advance=86.313<br>settle_transport=7.925<br>settle_background_migrations=5.710<br>assess_arrivals=4.014 | dispatch=572.656<br>dynamic_crisis_signals=250.444<br>match=247.319<br>priorities=79.559<br>policy_admin=67.090 |
| 120 | 多核 | refresh=421.087<br>transport.advance=126.605<br>settle_transport=10.510<br>settle_background_migrations=8.111<br>assess_arrivals=5.027 | dispatch=482.735<br>match=187.371<br>support=42.003<br>dynamic_crisis_signals=41.086<br>settle_population_day=34.913 |

日志中的 refresh 对应 refresh_administrative_markets，transport.advance 对应 Operations::advance，settle_transport 对应 MacroEconomy::settle_transport。boundary 是 advance_domain_boundaries 内的下一事件选择。actions_territory 含行动和领土命令。match 对应 match_centers / match_quotes。dispatch 是 dispatch_center_offers 的报价和提交段，sort 和 priorities 单列。policy_admin 含贸易限制、改道和市场刷新。residents 对应 finish_resident_settlement，industrial_shifts 对应 settle_industrial_plants 内的排班和生产。dynamic_crisis_signals 包括 inspect_dynamic_crises 的前置准备。

### 第四个月仍有的开销

第 120 天，95 次日内推进从 9,111.027 毫秒降至 578.423 毫秒。私人货运结算从 6,026.599 毫秒降至 2.200 毫秒。宏观货运结算从 555.575 毫秒降至 10.510 毫秒。当前日内主要耗时为市场刷新 421.087 毫秒和运输事件推进 126.605 毫秒。

派单占用共享线路和账户，提速低于危机计算。第 1、30、60、90 天的 dispatch 分段比原基线慢，完整日结均有下降。

| 分段 | 单线程 ms | 默认多核 ms | 单线程 / 多核 |
|---|---:|---:|---:|
| dispatch | 572.656 | 482.735 | 1.19× |
| dynamic_crisis_signals | 250.444 | 41.086 | 6.10× |
| match | 247.319 | 187.371 | 1.32× |
| sort | 49.950 | 30.873 | 1.62× |
| priorities | 79.559 | 21.892 | 3.63× |
| shift_labor | 27.530 | 4.544 | 6.06× |
| residents | 57.033 | 26.311 | 2.17× |

第 100–120 天多核日结中位数为 1,039.270 毫秒，最大值为 1,139.047 毫秒。第 88 天仍有峰值，基线、单线程和多核日结分别为 3,235.268、3,176.664 和 2,645.550 毫秒。该日没有采集分段，无法归因。以上数据说明第 4 个月的持续等待缩短，不能证明窗口每一帧都流畅。

## 冷数据和并行提交

- 历史流水按入账顺序保存为类型化记录，保留原始非标准编码。实时余额与历史分离。企业留存收益、分红时间、柜台资金来源按账户增量更新，读档按流水重建。全量存档和账本校验仍读取历史。
- 运输系统记录有变化的预约号。宏观货运按预约号定位，按原下单序号处理扣留、退款和到货。完结批次退出在途索引，保留当日到货和历史收据。私人货运到站时才建立本次贸易政策，已到站但受阻的批次继续逐次检查。
- 按市场计算报价、供给、补货、居民消费和生产。订单按原比较器稳定排序。每 4,096 项为一个报价窗口，按原优先级入账。前序成交占用的线路或两端市场有重叠时重新计算。紧急宽线路径仍按原顺序查询。没有改动套利规则、计算频率或军队更新。
- 按行政区并行计算危机读数，按行政区 ID 归并。按居住池计算劳动力、出生和死亡，按原人口顺序累计浮点量。工厂竞争同一劳力、工时和资金时仍串行扣减。

下表为在实际计算中记录的不同 Rayon 工作者数，按重定价、撮合、派单报价、危机、劳动力排列。0 表示当天未走该分支。线程计数按整天统计。

| 天 | 单线程 | 默认多核 |
|---:|---|---|
| 1 | [0, 1, 1, 1, 1] | [0, 20, 20, 20, 20] |
| 30 | [1, 1, 1, 1, 1] | [20, 20, 17, 20, 20] |
| 60 | [1, 1, 1, 1, 1] | [20, 20, 17, 20, 20] |
| 90 | [1, 1, 1, 1, 1] | [20, 20, 17, 20, 20] |
| 120 | [1, 1, 1, 1, 1] | [20, 20, 20, 20, 20] |

## 世界状态和经济规模

三轮各 120 天，逐行核对 markets、factories、volume、active、ledger、cash。volume 为当天全球各商品成交量之和，按首个市场商品键顺序相加。以原始输出的浮点值比较。逐日独立计算现金余额扣除银行负债后与获授权货币总量的差值。每轮每天均为 0。

| 天 | 市场 | 工厂 | 当日成交量 | 在途批次 | 账本笔数 | 单线程与基线、多核与两者逐字节相同的完整快照大小（字节） |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 331 | 460 | 1938639.2224502477 | 685 | 8094 | 26767706 |
| 30 | 331 | 461 | 1584767.9441420876 | 5105 | 199873 | 321314849 |
| 60 | 331 | 463 | 1396316.5879805759 | 5077 | 378091 | 589730567 |
| 90 | 331 | 463 | 1340952.057845305 | 5181 | 548615 | 853014326 |
| 120 | 331 | 464 | 1304700.0493477173 | 5374 | 716380 | 1115817456 |

| 天 | 基线与修复后相同的订单数 | 相同的按序报价数 | 相同的成交批数 | 贸易政策表建立次数（基线 → 多核） |
|---:|---:|---:|---:|---:|
| 1 | 10521 | 4186 | 685 | 7 → 7 |
| 30 | 265532 | 127212 | 702 | 1319 → 36 |
| 60 | 290605 | 156636 | 655 | 1296 → 14 |
| 90 | 280522 | 147425 | 616 | 1302 → 11 |
| 120 | 270987 | 134223 | 644 | 1324 → 16 |

快照比较使用 `serde_json::to_vec(&world.snapshot())`，直接比较长度和全部字节。检查五个采样日，其他日期核对逐日字段。完整快照含账本历史，生成、保存和恢复的开销会随存档增长。

第 15 天用 `write_native_slot` 写入原生存档，`read_native_slot` 读回后的 179,746,241 字节与保存前一致。再按原步长逐日推进 15 天，每天检查现金差额。第 30 天 321,314,849 字节与基线连续推进相同。

## 复测条件

在 `rust/strategic-host` 目录使用原版 PowerShell 脚本和共享构建缓存。设置 `WWO_FORMAL_MAP_DATA` 为原始输出中的正式地图目录，设置 `WWO_PERF_DIR` 为同一个已存在的快照目录。先在计时提交上运行 `WWO_PERF_RUN=baseline`，再在修复提交上依次运行 `single` 和 `multi`。仅 single 设置 `RAYON_NUM_THREADS=1`，其他两轮不设置该变量。每轮使用相同命令。

```powershell
./tools/wwo-cargo.ps1 test -CargoArguments @('--lib','formal_map_four_months','--','--ignored','--nocapture')
```

测试直接调用正式模拟域推进和原生存读档。报价数按原顺序处理的候选统计，工作线程预先计算后因冲突失效的报价不重复计数。没有启动图形窗口、替换正式 EXE、做全仓回归或合并 main。
