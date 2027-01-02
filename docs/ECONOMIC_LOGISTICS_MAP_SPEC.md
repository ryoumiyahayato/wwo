# WWO 经济地图（物流流网）设计与接口规格

适用工作树：`D:\programs\WWO\wwo-population-foundation-v32`

核心原则：经济地图的唯一通用抽象为**有向物流网络（Node + Edge + Flow）**。不为工厂、银行、商号、租界或走私各自建立特例地图机制。所有微观经济活动只有改变节点供需/资金或通道容量/成本/通断时，结果才进入地图层。

---

## 一、系统边界与 UI 入口定位

### 1.1 地图层与抽屉层分工

| 层级 | 职责 | 不包含的内容 |
| --- | --- | --- |
| 地图层 | 表达空间流转关系（节点吞吐/净余缺/状态、通道负荷/通断、货流方向/状态），并承载起点到终点的物流预览、下单与滞留改道操作。 | 银行内账、企业微观排产、破产清算、商会谈判、个人完整账务清单、全部 67 种商品的同屏余缺。 |
| 抽屉层 | 承载银行、企业经营、个人持仓、在途货批清单、长期贸易路线增删改查、破产兼并及市场买卖结算。 | 不在抽屉内复制地图路由与空间聚合逻辑；只消费统一接口。 |

### 1.2 入口归属（已定稿）

- 左上角国旗点击打开 `Drawer::Register`（“政务簿”，见 `rust/strategic-host/src/formal_ui.rs:871-884` 与 `rust/strategic-host/src/formal_ui/gameplay.rs:285-301`），仅承载国家/政权职责。**商业与物流账务不得挂在国旗底下。**
- 不放在地图快捷位，也不塞进底部地图模式栏（`Menu::MapModes`，见 `formal_ui.rs:1929-1959`）。
- **现阶段入口**：作为个人可用功能挂在**左下角人物入口体系内**（`formal_ui.rs:908-926`，人物头像 `[34., h-168., 88., 124.]`、`Command::Player` / `Page::Character` 及侧边按钮 `accounts`→`Page::Finance`、`belongings`→`Page::Property`、`relations`→`Page::Relations`）。待后续组织系统完善与界面迭代时，再决定是否拆出独立“商簿”按钮；底层数据接口保持不变。

---

## 二、唯一通用抽象：Node + Edge + Flow 与显示口径

### 2.1 三类图元

| 图元 | 模拟数据来源 | 地图展示变量 | 口径与交互规则 |
| --- | --- | --- | --- |
| 节点 (`Node`) | `LocalMarket` + `TransportNode`（市场中心 / 产区 / 港站） | 规模、状态（正常 / 缺货 / 压港）；单品口径下附加净余缺与电报报价 | 小厂、农庄与散户留在背景统计池，不逐个绘制图标，仅通过节点供需与价格体现。 |
| 通道 (`Edge`) | `TransportSegment`（铁路 / 海运 / 内河 / 陆路 / 口岸）+ 双边关税/封锁策略 | 运力负荷（线段颜色）；通断状态（畅通 / 限流 / 封锁中断的颜色或断线符号） | **通行成本（运费 + 关税）不在地图常驻显示**，仅在悬停或点击通道时通过按需查询在信息卡展示。 |
| 流 (`Flow`) | `FreightLot` / `TradeCarriage` | 方向、货量、状态（`InTransit` / `Interrupted` / `Rerouted`） | 商业套利、工厂补料、政府调粮、军需前送均统一归约为真实货批流。 |

### 2.2 两种显示口径

- **综合口径（默认，`commodity = None`）**：不显示 67 种商品净余缺。节点只显示吞吐/成交规模与状态（正常 / 缺货 / 压港）；通道显示总负荷率与通断状态；流显示可见范围内的汇总货流。
- **单品口径（`commodity = Some(id)`）**：同一套图元按该商品重算，不换界面。节点改为区分供给源 / 需求汇 / 平衡，政区底色（可选开关）显示该商品的电报报价温差；流只保留该商品的在途、滞留与改道货批。
- **辅助层**：自然资源（`resource_map.rs`）保留为独立辅助滤镜开关，不与物流流网抢占主视图。

### 2.3 可见度双轨（已定稿）

| 观测范围 | 流 (`Flow`) 可见性 | 节点报价与库存 | 通道信息 |
| --- | --- | --- | --- |
| `ViewerScope::Player { actor_id }` | 仅显示**本人持有或已获授权组织**的货批。 | 严格读取 `formal_bootstrap/market_quotes.rs` 的电报延迟快照（`market_quote_snapshot`、`market_quote_delay_minutes`），无成交时段留空。 | 仅显示公开可达性、负荷等级与已公布的封锁/限流状态；关税与运费在点击详情时按当前规则计算。 |
| `ViewerScope::DebugGlobal`（观察者 / Debug） | 显示全球公开干线的汇总货流量与全部真实在途状态。 | 可读取当前市场快照用于平衡排查。 | 显示真实 `used_units` / `capacity_units` 与封锁原因。 |

### 2.4 缩放尺度（沿用全球统一 2 km 底线，不换机制只做聚合）

- **远景（> 25 km）**：跨区主干聚合流 + 核心枢纽节点 + 可选政区单品报价色。
- **中景（5–25 km）**：省际/支线通道负荷 + 港站节点 + 在途/滞留载具簇。
- **近景（2–5 km）**：抽象线条与底色退隐，落回 3D 城市场景与既有 `pick_city`（港站 / 工业地块）。

---

## 三、现有代码盘点与收口映射

以下模块均位于 `D:\programs\WWO\wwo-population-foundation-v32\rust\strategic-host\src\`。

| 现有文件 | 关键既有符号 | 当前割裂点 / 限制 | 收口方式 |
| --- | --- | --- | --- |
| `transport/mod.rs`、`transport/operations.rs` | `TransportNetwork`、`TransportNode`、`NodeKind`、`TransportSegment`、`SegmentProfile { travel_minutes, cost_units, capacity_units, risk_points }`、`ModeSet`、`Operations`、`OperationsState`、`Plan`、`Traffic`、`ServiceCapacity`、`ActiveVehicle`、`quote`、`quote_service`、`reserve`、`reserve_freight` | 通道数据与经济节点、负荷展示未统一成一套只读视图。 | 作为 `Edge` 拓扑、容量与路由询价的唯一事实来源。 |
| `formal_freight.rs` | `FreightBook`、`FreightLot`、`FreightState::{Purchased, InTransit, Interrupted, Delivered, Sold}`、`buy_freight`、`organization_freight_offer`、`buy_organization_freight`、`quote_freight`、`dispatch_freight`、`dispatch_quoted_freight`、`settle_freight`、`freight_sale_quote`、`sell_freight`、`freight_for_reservation`、`freight_lots` | 已具备买货、扣款、预约发运、滞留、交付、出售闭环，但缺乏长期路线与地图级统一预览/改道出口。 | 作为 `Flow` 与真实货权扣款的唯一执行层；`StandingRoute` 直接挂入 `FreightBook`。 |
| `formal_trade_arbitrage.rs` | `Consignment`、`Order::landed`、双边关税与运费净利排序 | 计算逻辑耦合在每日自动商号拍卖内部，未对地图预览开放。 | 抽出只读的运费 + 双边关税 + 参考毛利估算函数，供 `preview_shipment` 和 `query_edge_detail` 复用。 |
| `formal_bootstrap/market_quotes.rs` | `MarketQuoteSnapshot`、`stock_milli`、`out_of_stock`、`market_center_at`、`market_quote_delay_minutes`、`market_quote_snapshot`、`player_market_quote` | 与地图物价调色板、`thematic_overlays` 读数口径未完全打通。 | 作为 `Player` 视角节点价格、库存与电报延迟时间的唯一来源。 |
| `state.rs`、`thematic_map.rs`、`thematic_overlays.rs` | `legend`、`palette`、`MARKET_HEAT`、`ADMIN_MARKET_STATUS`、`ThematicLayer`、`ThematicOverlayCache`、`MARKET_WEIGHTS` | 物价色块与市场能力圆环各自一套切换入口和面板状态。 | 收拢为经济地图统一的背景底色开关与枢纽状态输入，不再单独维护平行商业专题页。 |
| `transport_scene.rs`、`transport_ribbons.rs`、`freight_overlay.rs` | `TransportScene`、`update_map`、`update_flows`、`update_freight`、`Kind`、`Chart`、`Path`、`MAX_RIBBON_QUADS`、`Lod`、`VehicleKind`、`GeometryEvidence`、`Marker`、`Warning`、`WarningReason`、`Frame`、`Stats`、`update`、`hit_test` | 线、载具、封锁警示分散在两套更新路径，且未按 `ViewerScope` 区分玩家货批与调试汇总流。 | 改为消费 `LogisticsMapSnapshot` 与按需 `EdgeDetail`，保留既有几何源、贴地丝带与 LOD 聚合预算。 |
| `resource_map.rs` | `State`、`Command`、`draw_layer`、`draw_panel` | 当前位于经济地图右侧面板。 | 保留为独立辅助资源滤镜开关。 |
| `formal_ui.rs`、`formal_ui/gameplay.rs` | `Page`、`Menu::MapModes`、`Drawer::Register`、`Command::Player`、`Command::PortraitAction` | 商业账务无独立于国旗的统一归属入口。 | 现阶段将商业/物流操作与账务入口挂入左下角人物体系，不挂在 `Drawer::Register`（政务簿）底下。 |

---

## 四、标准化接口与数据结构契约

建议新增只读投影与查询入口模块：`rust/strategic-host/src/logistics_map.rs`。

### 4.1 只读流网投影契约

任何渲染器、HUD 面板与 Debug 工具只读同一份快照，不得各自直扫 `LocalMarket` 与 `FreightBook`。

```rust
pub enum ViewerScope<'a> {
    Player { actor_id: &'a str },
    DebugGlobal,
}

pub struct LogisticsQuery<'a> {
    pub scope: ViewerScope<'a>,
    pub commodity: Option<&'a str>, // None = 综合吞吐口径；Some(id) = 单品净余缺与流网
}

pub struct LogisticsMapSnapshot {
    pub revision: u64,
    pub observed_minute: i64,
    pub nodes: Vec<NodeView>,
    pub edges: Vec<EdgeView>,
    pub flows: Vec<FlowView>,
}

pub struct NodeView {
    pub node_id: String,            // 对应 TransportNode / 市场中心标识
    pub place_id: Option<String>,
    pub lon_lat: [f64; 2],
    pub throughput_scale: u16,      // 0..=10_000 归一化规模，用于圆环大小
    pub status: NodeStatus,
    pub commodity_balance: Option<i64>, // 仅在 commodity = Some 时填充（净供给为正，净缺口为负）
    pub quote_price_centimes: Option<i64>,
    pub quote_delay_minutes: Option<i64>,
}

pub enum NodeStatus {
    Normal,
    Shortage,
    Congested,
    NoData,
}

pub struct EdgeView {
    pub segment_id: String,
    pub from_node: String,
    pub to_node: String,
    pub mode: TransportMode,
    pub load_bp: Option<u16>,       // 0..=10_000（已占用 / capacity_units）
    pub load_band: EdgeLoadBand,
    pub access: EdgeAccessStatus,
}

pub enum EdgeLoadBand {
    Idle,
    Moderate,
    Saturated,
    Congested,
    Unknown,
}

pub enum EdgeAccessStatus {
    Open,
    Restricted,
    Blocked,
}

pub struct FlowView {
    pub flow_id: String,            // Player 下为货批 ID；DebugGlobal 下为干线聚合键
    pub segment_id: String,
    pub from_node: String,
    pub to_node: String,
    pub quantity_milli: i64,
    pub status: FlowStatus,
    pub commodity: Option<String>,
}

pub enum FlowStatus {
    InTransit,
    Interrupted,
    Rerouted,
}
```

**缓存失效规则**：`revision` 仅在以下条件发生时递增并重建快照——日结完成、`FreightBook` 货批状态变更、`TransportNetwork` 通道容量/通断/几何变更、`ViewerScope` 或 `commodity` 口径切换。禁止在渲染帧循环中无条件全图重算。

### 4.2 按需通道详情查询（成本不铺图）

通道成本（运费与关税）仅在用户悬停或点击某条 `Edge` 时调用：

```rust
pub struct EdgeDetail {
    pub segment_id: String,
    pub mode: TransportMode,
    pub capacity_units: u32,
    pub used_units: Option<u32>,        // Player 视角若无权读取总量则为 None 或仅显示负荷档位
    pub base_fare_centimes: Option<i64>,
    pub bilateral_tariff_bp: Option<u16>,
    pub access: EdgeAccessStatus,
    pub status_reason: Option<String>,  // 例如封锁、禁运、线路维修
}

pub fn query_edge_detail(
    world: &InitialWorld,
    segment_id: &str,
    scope: ViewerScope<'_>,
    commodity: Option<&str>,
) -> Option<EdgeDetail>;
```

### 4.3 地图级物流操作契约（真实资产与权限硬约束）

- **路由与净利预览**（只读，不扣款）：

```rust
pub struct RoutePreview {
    pub from_node: String,
    pub to_node: String,
    pub commodity: String,
    pub quantity_milli: i64,
    pub segments: Vec<String>,
    pub travel_minutes: i64,
    pub purchase_centimes: i64,
    pub fare_centimes: i64,
    pub tariff_centimes: i64,
    pub estimated_revenue_centimes: Option<i64>, // 严格基于电报延迟报价
    pub estimated_margin_centimes: Option<i64>,
    pub quote_delay_minutes: Option<i64>,
}

pub enum DenyReason {
    ReadOnlyObserver,
    Unauthorized,
    InsufficientCash,
    InsufficientStock,
    NoReachableRoute,
    RouteBlocked,
    QuoteUnavailableOrExpired,
}

pub fn preview_shipment(
    world: &InitialWorld,
    actor_id: &str,
    from_node: &str,
    to_node: &str,
    commodity: &str,
    quantity_milli: i64,
    modes: ModeSet,
) -> Result<RoutePreview, DenyReason>;
```

- **单笔货批执行**：通过校验后复用 `formal_freight.rs` 的 `buy_freight` + `dispatch_quoted_freight`（或针对已有 `FreightState::Purchased` / `FreightState::Interrupted` 货批直接调用 `dispatch_freight` / `dispatch_quoted_freight`）。买入即实扣现金与真实库存，运输中货权归买方 `FreightLot`，到站出售走 `freight_sale_quote` + `sell_freight`。**不得凭空生成资金或库存。**
- **滞留处理**：点中 `FreightState::Interrupted` 货批后，支持 `reroute_interrupted_lot(lot_id, new_to_node)`（重新询价并发运，实扣改道运费）或就地调用 `sell_freight(lot_id, quoted_unit_price)`。

### 4.4 长期贸易路线契约（`StandingRoute`）

直接挂在 `formal_freight.rs` 的 `FreightBook` 内，不建立第二套货运系统：

```rust
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub enum RouteStatus {
    Running,
    PausedNoCash,
    PausedNoStock,
    PausedBlocked,
    PausedLowMargin,
    Disabled,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StandingRoute {
    pub id: u64,
    pub owner: String,              // 当前先以个人账户/角色标识持有；组织完备后统一复用 OrgId
    pub commodity: String,
    pub from_node: String,
    pub to_node: String,
    pub batch_qty_milli: i64,
    pub interval_days: u16,
    pub next_run_day: i64,
    pub min_margin_bp: i32,         // 电报参考毛利低于此阈值时暂停本次发运
    pub active: bool,
    pub last_status: RouteStatus,
}
```

- **存档兼容**：在 `FreightBook` 中以 `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]` 增加 `standing_routes: BTreeMap<u64, StandingRoute>`，保证无该字段的旧存档直接读取为空表。
- **日结规则**：当日达到 `next_run_day` 且 `active == true` 时：
  1. 按电报延迟报价调用 `preview_shipment` 校验通道连通与 `min_margin_bp`。
  2. 校验真实可用现金与起点库存。
  3. 全部通过 → 调用现有 `formal_freight` 接口创建一笔真实 `FreightLot` 并实扣现金，置 `last_status = Running` 并推进 `next_run_day += interval_days`。
  4. 任一不满足 → 跳过本次发运，写入对应的 `Paused*` 状态，**严禁赊账或凭空补货**。

---

## 五、通道建设与扩容的低开销性能约束

1. **扩容不改几何**：铁路复线、港口泊位扩建、航道疏浚一律修改既有 `TransportSegment.profile` 的 `capacity_units`、`travel_minutes` 或通断标志 `open`。渲染侧只更新对应线段颜色与状态缓冲，**零顶点重建**。
2. **新增路段竣工一次追加**：施工期间只以轻量 2D 虚线标记起止节点（复用 `overlay::Mesh`）；仅在竣工时刻向 `TransportNetwork` 追加一条 `TransportSegment`，递增一次 `network_geometry_revision: u64`，触发 `transport_scene.rs` 单次增量刷新。平时运行帧开销为零。
3. **不触碰地形与 PBR 贴图**：通道渲染继续走 `transport_ribbons.rs` 贴地丝带层（读取既有高程采样），不切地形分片、不改底层纹理。

---

## 六、三阶段实现路线图（执行代理施工清单）

### 阶段一：统一只读流网接口 + 双轨可见度 + 人物内入口

- **目标**：建立 `logistics_map.rs` 统一 `LogisticsMapSnapshot` 与 `query_edge_detail`；将现有物价、市场能力枢纽、通道负荷与在途载具收拢到同一口径切换器（综合 / 单品）；落实 `ViewerScope::Player` 与 `ViewerScope::DebugGlobal` 双轨过滤；在左下角人物体系内增加商贸/物流入口（不挂国旗 `Drawer::Register`）。
- **预计改动文件**：`rust/strategic-host/src/logistics_map.rs`（新增）、`rust/strategic-host/src/lib.rs` 或 `main.rs`（模块挂载）、`rust/strategic-host/src/thematic_map.rs`、`rust/strategic-host/src/transport_scene.rs`、`rust/strategic-host/src/freight_overlay.rs`、`rust/strategic-host/src/formal_ui.rs`、`rust/strategic-host/src/host.rs`（及 `host/map.rs`）。
- **非目标**：本阶段不新增通道扩建、不改拥堵运价公式、不新增长期路线自动下单。
- **局部检查要点**：
  - `commodity = None` 时不返回全量 67 种余缺；`commodity = Some(id)` 时节点净余缺与延迟报价正确填充。
  - `ViewerScope::Player` 严格过滤掉非本人/非授权组织的货批；`ViewerScope::DebugGlobal` 返回公开干线汇总流。
  - 重复查询且无状态变更时 `revision` 不递增，不触发重建。

### 阶段二：地图级物流操作（单笔货批 + 长期路线）

- **目标**：在地图上接入“选起点节点 → 选终点节点”的 `preview_shipment` 路由与电报净利预览；打通真实扣款下单、滞留货批地图改道/就地出售；在 `FreightBook` 接入 `StandingRoute` 持久化与日结自动执行。
- **预计改动文件**：`rust/strategic-host/src/formal_trade_arbitrage.rs`（抽出只读估算函数）、`rust/strategic-host/src/formal_freight.rs`（`StandingRoute` 持久化、日结、滞留改道出口）、`rust/strategic-host/src/logistics_map.rs`、`rust/strategic-host/src/formal_ui.rs`、`rust/strategic-host/src/host/map.rs`。
- **非目标**：本阶段不引入组织权限体系重构（保留 `owner: String` 对接当前个人与既有账户）、不新增独立 3D 模型。
- **局部检查要点**：
  - 余额不足、无货、观察者模式、航道封锁均返回明确 `DenyReason`，账户现金与库存零变动。
  - 滞留货批改道生成真实新预约并扣除新运费；旧货批状态与货权守恒。
  - `StandingRoute` 在缺现金、缺库存、封锁、低毛利时正确落入对应 `Paused*` 状态且不赊账；含空/非空 `standing_routes` 的存档往返正常。

### 阶段三：通道容量博弈与低开销通道建设

- **目标**：消除宏观发运固定批次上限造成的遍历顺序偏差，使通道容量真正按 `capacity_units` 竞争并反馈拥堵/延误/动态运价；实现属性扩容（零几何重建）与新增路段竣工一次追加（`network_geometry_revision`）。
- **预计改动文件**：`rust/strategic-host/src/transport/mod.rs`、`rust/strategic-host/src/transport/operations.rs`、`rust/strategic-host/src/transport_scene.rs`、`rust/strategic-host/src/formal_freight.rs`、`rust/strategic-host/src/logistics_map.rs`。
- **非目标**：不切地形网格、不改 PBR 贴图。
- **局部检查要点**：
  - 高负荷通道在快照中准确落入 `Saturated` / `Congested`，并影响对应排队或报价。
  - 修改既有 `SegmentProfile` 容量或耗时不递增 `network_geometry_revision`，不触发全图几何重建。
  - 新增路段仅在竣工时递增一次 `network_geometry_revision` 并完成增量刷新。

---

*执行纪律提示*：各阶段的实机验证与合入节奏由项目负责人按进度决定。施工时只运行与当前改动相关的局部检查，不跑全仓库回归，不主动计算 SHA256/MD5 或生成额外指纹清单。
