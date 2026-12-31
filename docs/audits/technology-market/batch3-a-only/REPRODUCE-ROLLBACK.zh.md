# A-only：复现、边界与回退

限定：在独立云端/测试工作树，以 1fb9b25582e199c4465a72a1f8d14010d72ba38a 为父，仅使用冻结的 A；不要叠加 B、其他工业/科研候选。与原 A 09268cece17a3a98b8991f508b0e9f98aeb790f3 的四个改动文件逐个 Git blob 相等；此处把源改动重新落在纯主线，不引入原审计分支祖先。补丁 SHA-256 33d0b96fb7e553add837191db7f9c3ce9e1bf5c6b7e7fb73ee60bba6610ca301。git apply --check 可以检查干净原主线；用独立索引前向/反向分别核出树 3d1d3f6cc20040c22870b20ebe5b051af988685c 和 d8ff5344f9c440e0694019fd7b245c485471eb25。

## 可复现观测
1. 在空目录设 OUT，并把独立项目工作树放在 OUT/repo；将 A 应用到该工作树。按项目正式地图准备流程配置 data/maps/regional-2026-11-14/world.json 和 hydrology water-geometry.qwg。两者 SHA-256 分别为 e800895f08f8b5238f11d577b3b98caaed5c0ee7bbd718ef3703843f0d4e62b6、2bb82e3ab68050b59fdde7ba83a36e16997143e50a22c233f055aafdceba18b6。不能替换空行政区/无海岸的另一个世界。无需启动游戏。
2. 在 OUT/repo/rust/r4observer 复制 strategic-host/src，使用附带 observer/Cargo.toml、Cargo.lock、build.rs，并将 observer/append-readonly-method.rs 追加到拷贝的 src/formal_bootstrap.rs。把 instrument.py、instrument5.py 放到 OUT，并按顺序执行，得到与基准相同的货架、工坊、付款/工资追踪和初始写入点；两个脚本只改观察器副本。核对输出 observer.rs 与附带 observer/observer.rs 的 SHA256。不得在候选源码中插桩。
3. Rust 1.100.1；示例：RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=/absolute/out/target CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo build --offline --manifest-path rust/r4observer/Cargo.toml --bin r1observer -j2。保持独立可写 Cargo/target。实际编译耗时 6m58s，Rust 无诊断；旧 Cargo 缓存数据库报告 last-use tracking 写入空间不足，不影响新 target 编译/执行。
4. 在 OUT/repo 以 RAYON_NUM_THREADS=2，WWO_R5_OPENING=/absolute/out/opening，WWO_R4_TRACE=/absolute/out/evidence/events.jsonl 运行 /absolute/out/target/debug/r1observer 7 /absolute/out/evidence 。每个输出目录预先建立；追踪文件不能和其他运行共用。生成测试新局 WorldBootstrap::create("country_fra")，统一每日跨 1440 分钟。附带 ledger/market 摘要；每日独立原始原生 WWOB/JSON 与事件追踪另存私人材料。
5. 退出全世界运行后，另设 WWO_R4_TRACE=/absolute/out/evidence-old/events.jsonl；取消 WWO_R5_OPENING，运行 r1observer 3 /absolute/out/evidence-old /absolute/immutable/main-day2.wwob，仅使用 main 生成的测试存档。不要用 A 生成的档冒充旧档。对比复写的 D2、随后推进一日的 D3 和主线对应证据。交易由主线原生解析器解码，不以 UI 报价/需求冒充实付。
6. 重算市场用 observe_evidence.py；各日流水 compare_freight.py；开局写入 verify_opening.py；事件多重集合（并行顺序无意义）、账务及日总量 finish_audit.py；原生本地差量 local_and_old.py。脚本开头的 R/P 等是取证环境目录，移交时将其映射到正确的 OUT 与只读上批基准目录。观察器使用同一顺序、同一世界数据、同一原生读档逻辑；不需要重跑以前的六种 A+B 用例。不能将七日相同解释为工业短缺、科研等其他系统已修复。
## 所有权与回退
A 改动仅四处：formal_bootstrap.rs（新增存档开局版本）；formal_bootstrap/opening.rs（仅新局选择 V2、资源与旧 BatchX 共用正确目录）；formal_macro.rs（中性基准初始化和针对性用例）；formal_save_io_tests.rs（兼容性针对性用例）。观察器/数据不进入运行逻辑。B 单列保留；科技、工业、组织和市场主体不被修改。
未正式落地；放弃此候选时不用动 main 或存档。要回退试验，用独立工作树切回原主线，打开保留原件的旧测试档。新版能读旧档，不等于旧程序能读 V2 的新档。已经生成 V2 世界时不得简单删版本标记、覆盖存档或套用旧中性基准：保留 V2 reader/中性基准或先做专项验证的显式转换。项目玩家存档从未接触。不得用删旧档模拟正常读档。
