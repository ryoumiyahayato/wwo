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

正式 D90 尚未完成。未写入示例或估算比例。
