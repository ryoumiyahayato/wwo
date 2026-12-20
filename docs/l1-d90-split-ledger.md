# L1 D90 分账：只读观察入口

新增正式宿主示例，不改宿主经济规则、存档或 Cargo 依赖。使用完整地图目录启动英伦开局，每 15 个游戏分钟走一次正式步进。输出目录必须不存在：

    RAYON_NUM_THREADS=4 cargo run --locked --features winit/x11 --example l1_split_ledger -- MAP_DATA NEW_DIR

Windows 使用仓库的 wwo-cargo.ps1 包装正式 Cargo 命令。

| 输出 | 口径 |
|---|---|
| market-goods.ndjson | 逐日、实际库存中心、65 种实物。期初/期末货架实读；原生产总量、家庭用量、进口和货架+赈济仓损字段照实输出。未知的独立科目为 null，不用差额回填。 |
| plant-lines.ndjson | 逐日逐厂登记的累计完成批次及非负差分，以及期末工艺配方。配方只用于定位，不能当作实际扣料、工时或当天运行的配方。 |
| transit.ndjson | 按发运库存中心与商品，独立观察期初/期末在途及期间出现的发运、确认入站（毛量）；未解释的差列单列。不是净货损。 |
| coverage.csv | 每天的观测覆盖与总现金差。总现金平不等于逐市场商品账平。 |
| production-mass-coverage.csv | 用目录单重换算候选路径的世界产出吨数与占比，只表示候选归类，不表示已核验的实际产源。 |
| production-coverage.csv | 将实读产量按目录和当日已登记厂线的候选路线归类：配方、明确原生、通用或多义。不是逐笔产源；不同商品的目录单位不能直接相加。 |

## 严格验收与当前边界

对账器使用独立科目、补偿求和和绝对误差 <= 1e-12。未知科目返回 Incomplete；不会把缺值当零，不会让不同市场的差额互相抵消。

现有只读接口不会发布实际产源、逐笔工业领料、组织/私人局部直供或所有在途退出的终结凭证。市场存量公开接口不含赈济仓余额，而仓损含两者。不能把目录候选分类当实跑产源占比，也不能以收尾差额充作调拨、货损或消费。完成严格验收仍需在实际成交及生产点获得已提交、包含中心/主体/商品/来源的事件量。

### 证据定位（基线 bdfc293d）

- 开放库存读口：[administration.rs](../rust/strategic-host/src/formal_bootstrap/administration.rs#L55-L60)，给的是各中心的商品状态，不含赈济仓。仓损含两者，见 [warehouse.rs](../rust/strategic-host/src/formal_macro/warehouse.rs#L201-L224)。
- 同一产出累加器会合并命名工厂、直接提料、实配方与通用生产；对照 [local.rs](../rust/strategic-host/src/formal_macro/local.rs#L1216-L1222)、[直接提料](../rust/strategic-host/src/formal_macro/local.rs#L1383-L1394)、[本地加工](../rust/strategic-host/src/formal_macro/local.rs#L1823-L1841)。
- 在途货可回运、销损或进入领取方私有库存；见 [detention.rs](../rust/strategic-host/src/formal_macro/detention.rs#L22-L48) 和 [直接调拨终结](../rust/strategic-host/src/formal_macro/detention.rs#L108-L141)。只看普通入站不会覆盖这些去向。

## 运行记录

正式宿主 cargo check --locked --lib --example l1_split_ledger --features winit/x11 已通过；编译告警与基线逐条一致（21 条，新增 0）。独立数量对账测试 5/5，正式宿主观察器定向测试 3/3，均零忽略。正式 D90 实测单列，不以目录候选比例代替。

## 获准的测试编译观察：实际分账

此后新增的记录点仅在 Rust 的 test 编译中存在，正常宿主/存档不保存或启用记录器。正式 D90 的步骤与原年度验收相同，每次推进 15 分钟；市场线程按中心独立收集，按已有确定顺序合并。

    RAYON_NUM_THREADS=4 WWO_FORMAL_MAP_DATA=MAP_DATA WWO_SPLIT_LEDGER_DIR=NEW_DIR \
      cargo test --locked --lib --features winit/x11 \
      formal_macro::l1_split_ledger::run::d90_formal_split_ledger -- --ignored --exact --nocapture

| 输出 | 正式观测 |
|---|---|
| market-goods.csv | 逐日逐中心逐商品，分列货架/赈济仓期初期末，实际配方投料产出、明确原生、通用路径，内部调拨、发运、到货、工业与家庭消耗、仓损，以及出入市场但未作为本地消费的交易。 |
| production-lines.ndjson | 已完成生产的中心、实际配方或厂线、产出、投入与工时。联产每个产物带同一个批次的证据，不按产物叠加投入或工时。 |
| transit.csv | 原发运中心、货物、发运与在途毛数量、终结、到站净量、损失、直接进入领用方库存，以及明确组织调拨航段的备查量。备查量是发运/到货子集，不重复计入货架账。 |
| daily.csv | 市场/商品条数、严格误差违规、未经浮点过账校准的原始误差、在途误差与正式现金差。 |
| production.csv / production-mass.csv | 实际生产分项与占比，明确原生不是兜底。跨商品以目录质量换算为吨；不能直接将各商品目录单位相加。 |

市售进入企业、私人、政府或自有货运库存在离开市场货架时列为出界，不重复计入市场工业消耗。预付工厂库存消耗属于相应厂线的实物投入。该边界不把企业外部库、人物持有物或自有货运舱单误当成市场货架；独立在途表范围是宏观已登记货运。

原始公式用独立的实际过账量核对；另外仅从指定浮点加减操作的操作数推导出机器舍入，不用期末余额推导舍入。原始差与计入经观测运算舍入的未解释差分别公布。限于操作数尺度两个机器精度的钳位单列，超过该界限的钳位仅列备查、不入对账校正，验收必须报错。不会以相对容差覆盖绝对误差，也不会将两类结果互相替代。


### 正式实测进度

- 已完成正式宿主定向检查与编译（既有 21 条普通检查告警，无新增；本次低内存 test 编译使用宿主 opt-level=0、128 CGU、不改 Cargo 配置）。
- 已核验 D2 检查点：333 市场 × 65 实物 × 2 日 = 43,290 行，现金差每日为 0；未解释账差超限 0 行，最大 1.77636e-15，宏观在途差为 0。
- 原始公式的浮点存储差另有 333 行超过绝对 1e-12，最大 1.40062e-10；机器钳位最大 8.88179e-16，非机器钳位 0 行。不可把这两套差值混称通过。
- 全量 D90 仍在运行，不用 D2 外推产出占比。
