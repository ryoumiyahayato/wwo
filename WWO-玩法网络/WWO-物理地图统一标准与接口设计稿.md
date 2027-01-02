# WWO 物理地图统一标准与接口设计稿

状态：**已收口归档（不再作为独立系统或独立地图维护）**。  
收口分支：`origin/feat/physical-map-slim-closure`（提交 `f49231fc9`，基于 `origin/main` `b807729d9`）。  
决策结论：经确认采用瘦身收口方案，**不构建独立 5 子视图物理地图系统，放弃人口与识字全图涂色**；相关能力已按真实职责并入既有模块与工作线。合入 `main` 后可删除「物理地图」对话。

---

## 0. 收口结果与后续归属

### 0.1 已落地改动（`f49231fc9`，12 文件）

1. **矿点实时字段与农林物候公共只读口**：`resource_layers/contract.rs` 的 `MineralSiteLiveState` 新增 `working_depth`、`seam_allowance_milli`、`extraction_today_milli`（`#[serde(default)]`）；`formal_bootstrap/minerals.rs` 按 `ViewerScope` 防透视门控填充，并补充 `resource_entry_district`；`formal_bootstrap/resource_query.rs` 抽离公共 `district_renewable_slots(AdminId)`，`query_resources` 维持纯 `DebugGlobal` 诊断口。
2. **资源叠加层切换实时防透视接口**：`resource_overlay.rs` 新增 `snapshot_live` / `overview_live`，矿物仅从 `live_minerals` 构建（不再回读静态开局矿账），支持 `Undeveloped`/`Halted`/`Depleted` 样式与 `mpp < 900` 近景八角徽章（战场拾遗、授权窖藏/沉船）及 `land_patches` 在 `mpp < 900` 自动退场；`resource_map.rs` 接入实时世界缓存、`invalidate()`、悬停实时状态/深度与目录 `Selection::Site` 防透视；`ui.rs` 传递 `written_world` 并在 `Mode::Military` 且 `mpp < 900` 时放行战场拾遗徽章。
3. **政区页口径拆分与本地矿务动作**：`formal_bootstrap/population_lookup.rs`（及 `formal_bootstrap.rs` 重导出）新增 `DistrictPopulationCoverage`、`DistrictPopulationReadout`、`district_population_readout`（主路径走 `district_resident_pools`，无区域图册/空分配时回退至唯一 1:1 `sources.district_census`，缺失识字率/文化/信仰保持 `None`）；`formal_ui/gameplay/pages.rs` 拆为「政区物理与人口」与「所属中心市场（经济与物流）」（`市场服务人口` 显式标为非本区户籍并附「打开商簿与物流」跳转）；`formal_ui/gameplay.rs` 与 `host/gameplay.rs` 接入 `DistrictMineralSurvey`/`DistrictMineralInvest`，并补齐 `RegionLeverAmplify`/`RegionLeverReduce`/矿务操作后的 `thematic.invalidate()`、`resources.invalidate()` 与 `last_palette = None`。
4. **兼容口清理**：`formal_macro/resources.rs` 的 `extract()` 直调 `extract_equipped(..., f64::INFINITY, [0.; 2]).0`，`extract_with_budget` 加 `#[cfg(test)]`（未改动经济 `capacity()` 公式）。

### 0.2 局部验证结果

- `wwo-cargo.ps1 check --tests`：通过（0 错误，改动文件 0 警告）。
- `wwo-cargo.ps1 test --lib formal_bootstrap::minerals`：通过（`1 passed; 0 failed`）。
- `wwo-cargo.ps1 test --lib formal_bootstrap::population_lookup`：通过（`2 passed; 0 failed; 1 ignored`）。
- `wwo-cargo.ps1 test --bin wwo-map-lab resource_overlay`：通过（`6 passed; 0 failed`）。
- `wwo-cargo.ps1 test --bin wwo-map-lab resource_map`：通过（`3 passed; 0 failed`）。
- `wwo-cargo.ps1 test --lib formal_macro::resources`：`17 passed; 3 failed`（均为 `main` `b807729d9` 既有基线失败，与本次 3 行 `#[cfg(test)]` 收口无关，已移交经济底座）：
  1. `mineral_lifecycle_allocates_real_hours_and_the_final_kg_only_once`（`resources.rs:843`）：`extract_with_budget` 在 `depth >= 1` 处传 `supplies = [0.; 2]`。
  2. `mineral_lifecycle_coastal_salt_survives_exhaustion_of_rock_salt`（`resources.rs:868`）：`day.capacity(0, 2., None)` 返回 `5.0`（期望 `4.0`），发生在调用 `extract()` 之前。
  3. `l0_seasons_district_harvest_and_market_output_over_365_days`（`resources.rs:1050`）：`shift.capacity(wheat, 1., Some(slot.id))` 返回 `28527.877522061797`（期望 `26046.203256599998`），发生在调用 `extract()` 之前。

未执行全量测试、CI 正式 Windows 构建及实机窗口截图验收。

### 0.3 后续维护归属（移交既有 5 条主线）

| 模块 / 待办 | 归属工作线 |
|---|---|
| 矿点实时态、`resource_overlay` / `resource_map`、勘探投资、农林物候、政区市场段、上述 3 个 `formal_macro::resources` 基线失败 | **经济地图 / 经济底座** |
| `Mode::Military` 近景战场拾遗（`≤ 72 km`）、兵员动员响应 | **军事系统** |
| `ethos.rs` ↔ `formal_character/{pool,levers}.rs` | **人物系统** |
| `org_core/ethos_bridge.rs` 派系消费点（仍守 0% 物理产出红线） | **组织系统** |
| 不再维护人口/识字全图涂色与独立物理地图 5 子视图 | 已放弃 |

---

## 以下为历史合并设计原文（存档对照）

---

## 1. 合并定位与交接说明

原有两个独立对话合并为 **物理地图（Physical World Map）**：

- 人口地图：`11f05bc2-0bba-404e-af6f-4f952b1d8994`（原设计稿 `WWO-人口地图与群体精神接口设计稿.md` 已由本稿取代）
- 资源地图：`9a28916d-6cf2-4548-9a8d-079536544008`（原 P74 后端移植分支 `07da4fed0` 已于 `47c905d92` 合入 `origin/main`）

核心原则：物理地图只表达**地球上真实存在的物理对象**（地貌水陆气候农时、常住人口与聚落、文化/识字/群体精神状态、自然土地与矿藏、战场拾遗、物理窖藏与沉船）。

`ui::Mode` 保持 4 项不变，不新增第 5 主图：

| 主图 (`ui::Mode`) | 职责边界 |
|---|---|
| `Mode::Geographic`（物理地图） | 自然地貌气候农时 + 人口与聚落（密度、文化识字、群体精神）+ 自然矿农/地下矿藏/战场拾遗与线索遗存。 |
| `Mode::Political`（政治地图） | 国家疆域、法理/实控、外交、动荡（`Unrest`）与政权危机。 |
| `Mode::Economic`（经济物流地图） | `Node + Edge + Flow` 物流网、电报延迟报价与商簿（见 `docs/ECONOMIC_LOGISTICS_MAP_SPEC.md`），不重复维护人口与矿点底座。 |
| `Mode::Military`（军事地图） | 50 / 25 / 5 km 军事格、兵牌与战线；视距 `≤ 72 km` 自动同步显示物理地图的战场拾遗图标。 |

---

## 2. 主线已落地代码底座盘点（基线 `origin/main` `b807729d9`）

新对话**严禁重造以下已合入模块**，直接消费其公开接口：

| 领域 | 已落地模块与锚点（相对 `rust/strategic-host/src/`） | 已具备能力 |
|---|---|---|
| L0 自然地理与季节 | `resource_geography/district_natural_traits.rs`、`l0_seasons` | 不可变自然特征（海岸/耕地/海拔/气候）与按日农时物候。 |
| 人口与群体精神底座 | `formal_population/ethos.rs`、`formal_bootstrap/economic_population.rs:247-281`、`formal_bootstrap/population_lookup.rs:29-45`、`data/historical_population_1900/opening_v45.json`、`culture_v2/catalog.rs` | 5 轴全整数万分比（`CivicOrganization` / `MarketConsumption` / `CivicMobilization` / `PrecautionarySaving` / `Mobility`）、单向观测基准、`EthosGeography::weighted`、`last_settled_month` 幂等门控、已挂 `formal_step.rs:555` 每 30 天执行；提供 `district_population_summary` / `district_ethos_profile`；澳洲 6 殖民地首府已全绑；`culture_v2` 含 87 类宗教归一与文化圈字典。 |
| 有限矿账与深层开采 | `mineral_lifecycle.rs`、`formal_bootstrap/minerals.rs:51-112`、`formal_macro/local.rs:2074-2090`、`formal_enterprise/market_production.rs:207,796-803` | 252 笔有限矿账（244 商品矿 + 金银各 4）；浅/深层 `working_depth` / `seam_allowance` / `extraction_at`；已挂 `formal_step.rs:543` 蒸汽排水勘探与贵金属提升；煤/机械实盘扣减。 |
| P74 广义资源与防透视门控 | `resource_layers/{contract,battlefield_salvage,hoards_treasures}.rs`、`formal_bootstrap/minerals.rs:82,233`、`formal_bootstrap/resource_query.rs:63` | 已于 `47c905d92` 合入 `main`。暴露 `mineral_site_live_states(&ViewerScope)`、`resource_layer_entries(&ViewerScope)`、`resource_viewer_for_player()`、`dispatch_mineral_survey`、`invest_mineral_mine`。`resource_query.rs:63` 已门控为仅 `DebugGlobal` 诊断口（内嵌 1,958 条 `occurrences_1900.json` 与 `renewables` 农时）。 |
| 极简人物 v2 | `formal_character/{traits,pool,levers,growth}.rs`、`data/character/minimal_traits_v2.json` | 5 层标签目录、按需抽头目、4 维 `ActionCoeff4` 与杠杆计划，已于 `b807729d9` 合入 `main`。 |

---

## 3. 统一硬性红线

所有物理地图子层与下游接线共同遵守：

1. **0% 物理产出或工时效率 Buff**。群体精神与人物特质只作用于社会组织、经济习惯、动员响应与消费偏好权重，禁止乘算单产、产能、工时效率或武器杀伤力。
2. **全整数万分比与零流水存档**。状态量与权重采用整数万分比确定性结算（`BTreeMap` / 升序 ID）；禁止按天积累事件流水数组；保持旧存档向后兼容与 WWOB 回放逐字节一致。
3. **地图架构红线**。`ui::Mode` 维持 4 项；不修改 `globe.wgsl` 绑定槽；不修改 `camera.rs`；不新增局部二进制补丁。
4. **模拟与表现彻底解耦**。模拟层不含 UI/RGBA/坐标；表现层严格只读，复用 `ThematicOverlayCache` 按日/月缓存，镜头平移与悬停零重算。
5. **统一 `ViewerScope` 防透视门控**。玩家默认视角消费 `world.resource_viewer_for_player()`，禁止全图透视未探明矿点、隐藏窖藏/遗失财宝或敌方秘密调动；全量排查仅限 `ViewerScope::DebugGlobal`。
6. **人口三口径严分**。本区常住人口（标注 `DirectCensus` 直属普查 / `LandWeightedShare` 土地权重分摊 / `Unmapped` 未覆盖）、单列城镇参考环、所属市场服务人口必须分别存储与展示。缺失维度保持 `None`（“资料未覆盖”），不补零。10 个无经济主体区（`9505–9511, 9513–9515`）固定涂 `NO_DATA_RGBA`。
7. **跨大洲验收门禁**。排除法国后须在至少 3 个大洲实测有效。

---

## 4. 物理地图前端视图与交互标准

统一收拢到 `Mode::Geographic` 下的互斥视图切换（复用 `thematic_map.rs` 的 `ADMIN_PALETTE_ROW_BYTES` `bits 18..20` + `row[12..16]` 与 `resource_overlay.rs` 屏幕叠加标记；`Mode::Political` 保留 `Unrest` 动荡总览）：

### 4.1 五个互斥子视图

| 子视图 | 底色（调色板 `row[12..16]`） | 叠加标记与交互数据源 |
|---|---|---|
| 1. **自然地貌与农时**（默认） | 纯净 QWG 地形，不涂专题底色 | L0 气候/土地利用/农时（`l0_seasons`）按需悬停。 |
| 2. **人口密度与聚落**（`PopulationDensity`） | 5 档对数常住人口密度色阶（`Unmapped` → `NO_DATA_RGBA`） | 仅绘制单列城市人口池/`city_reference` 圆环（半径 `∝ √城市人口`），不画市场覆盖圈。 |
| 3. **文化、识字与群体精神**（`PopulationCultureLiteracy` / `PopulationEthos`） | 二选一：5 档识字率色阶 或 群体精神偏离/动荡色阶（`unrest_bps >= 6000` 或活跃危机置 `CRISIS` 斜纹） | `culture_v2::Catalog` 主导文化/信仰、城乡比与 `ethos` 5 轴万分比悬停拆解。 |
| 4. **自然矿农与地下矿藏** | 可选半透明农林牧底色（`mpp < 900` 淡出） | 消费 `mineral_site_live_states(&ViewerScope)`（`Undeveloped` / `Active` / `Halted { reason }` / `Depleted`、浅/深层储量、开采率与深度）与农林季节槽；挂接 `dispatch_mineral_survey` / `invest_mineral_mine` 显式指令入口。 |
| 5. **战场拾遗与线索遗存** | 无大色块底色，保持纯净地形 | 消费 `resource_layer_entries(&ViewerScope)`（活跃战场残骸堆、经线索授权的窖藏/无主财宝/近岸沉船）。`Mode::Military` 在视距 `≤ 72 km` 时自动同步显示战场拾遗图标。 |

### 4.2 四档比例尺硬阈值与统一图标语法

比例尺阈值（按 `80 px` 标尺换算）：

| 档位 | 标尺 / `mpp` 范围 | 渲染行为 |
|---|---|---|
| 全球远景 | `> 640 km`（`mpp ≥ 8000`） | 政区底色、大矿带虚线外环、`54×54 px` 聚簇大标（上限 `144` 个，无文字）。 |
| 区域中远 | `72–640 km`（`900 ≤ mpp < 8000`） | `32×32 px` 聚簇（上限 `240` 标、`12` 标签），省会与主枢纽图标显现。 |
| 战区中近 | `25–72 km`（`312.5 ≤ mpp < 900`） | `mpp < 900` 强制淡出半透明大色块，露出干净地形；县镇、车站、`25 km` 野战残骸与近岸沉船按真实坐标逐点显现。 |
| 据点近景 | `2–25 km`（`25.5 ≤ mpp < 312.5`） | 常驻 3D GLB 模型接管地表；村落、`5 km` 据点与工业废墟、私密埋藏点显现。 |

统一几何语法（沿用 `map_markers.rs` 深炭黑描边）：

- **形状**：正菱形 `◆` = 先天矿藏/水力渔场；圆形 `●`/`◎` = 实存节点/在主仓库；八角方牌 `▣` = 非常规可提取物（战场拾遗/窖藏/无主财宝/沉船）；梭形 `➢` = 在途货批（经济地图共用 `freight_overlay.rs`）。
- **填色与边框**：实心彩色 + 实线黑边 = 正常/公开可交互；实心暗色 + 红底白 `!` = 异常停工/滞留；空心黑底 + 虚线铜边 = 待开发/仅凭线索可见；炭灰底 + 灰叉 `✕` = 已枯竭/锁死。

### 4.3 `formal_ui/gameplay/pages.rs` 政区页拆分规范

- **顶段「政区物理与人口」**（替换原 `L74-84` 裸查 `population_total(&region.id)`）：
  - 本区常住人口 + 口径标签（直属普查 / 土地权重分摊 / 资料未覆盖）；
  - 识字率、城乡比、`culture_v2` 主导文化/信仰；
  - 群体精神 5 轴摘要（仅列偏离 `5_000` 超过 `100 bp` 的轴，全中性显示“均衡”）；
  - 本区已探明矿点/农林季节与授权遗存摘要。
- **中段「所属中心市场（经济与物流）」**（`L85-111`）：
  - 原 `市场服务人口` 移入此段，显式标注 `市场辐射服务人口（非本区户籍）`；
  - 保留最多 3 条延迟报价摘要；
  - 末尾提供 `list.button("打开商簿与物流", Control::Open(Drawer::Commerce))`，不在政区页堆砌企业与货运账务。

---

## 5. 群体精神（`ethos.rs`）直连极简人物系统（`formal_character/`）契约摘要

仅使用既有 `minimal_traits_v2.json` 标签与 `ActionCoeff4`，0% 物理产出加成、零每日流水存档：

### 5.1 `ethos.rs` 5 轴 → `pool.rs` 抽头目标签加权

替换 `pool.rs:394-409` 均匀取模，改确定性整数加权抽取。基础权重 `100`，偏离量 `d = (axis_bp - 5_000) / 25`（`-200..=+200`），单标签权重 `clamp(20, 300)`：

| `SocialTraitAxis` | 正偏（`+d`）增权标签 | 负偏（`-d`）增权标签 |
|---|---|---|
| `CivicOrganization` | `cult_parliamentary`, `literate`, `per_incorruptible` | `per_suspicious`, `local_networks` |
| `MarketConsumption` | `per_mercenary`, `per_pragmatic`, `cult_coastal_mercantile` | `per_incorruptible`, `class_peasantry` |
| `CivicMobilization` | `per_zealous`, `cult_print_salon` | `per_pragmatic` |
| `PrecautionarySaving` | `per_suspicious`, `per_pragmatic` | `per_zealous`, `per_mercenary` |
| `Mobility` | `cult_coastal_mercantile`, `per_pragmatic` | `local_networks` |

`ActiveLeader` 初始双指标偏置：
- `mobilization_bp = (1500 + ((h1 >> 16) % 2500) + (CivicMobilization - 5_000) / 5).clamp(500, 8500)`
- `friction_bp = (1200 + ((h2 >> 16) % 2400) - (CivicOrganization - 5_000) / 5).clamp(500, 8500)`

### 5.2 主角「放大器 / 缩小器」→ `ethos` 与 `unrest_bp` 安全写回

- `ActiveLeader` 仅增 1 个标量 `#[serde(default)] pub last_lever_day: u32`；同组织冷却 `15` 天。
- 新增 `PopulationEthosState::{nudge_axis, relax_axis_toward_neutral}`（先检 `pools[pool] > 0`）：
  - **放大器**：`CivicMobilization` `+(80 * scale / 100).clamp(30, 250)` bp；若 `coeffs.efficiency >= 110` 则 `CivicOrganization` `+(40 * scale / 100).clamp(15, 120)` bp；`unrest_bp` `+(150 * scale / coeffs.stability.max(50)).clamp(50, 450)`（封顶 `10_000`）；暴露代价 `(220 * 100 / coeffs.stealth_risk.max(50)).clamp(60, 400)`。
  - **缩小器**：`CivicMobilization` **向 `5_000` 收缩** `(70 * scale / 100).clamp(25, 200)` bp（不越过 `5_000`）；`PrecautionarySaving` `+(40 * scale / 100).clamp(15, 120)` bp；`unrest_bp` `-(180 * scale / 100).clamp(60, 500)`（下限 `0`）。
- 写回后同步调用 `thematic.invalidate()`，次月由 `review_regional_ethos` 自然向地域基线回落。

---

## 6. 待施工断口清单（新对话按序实施）

1. **物理地图前端总装**：扩展 `thematic_overlays.rs`（`ThematicLayer` 增 3 项人口子层）并新增 `thematic_overlays/population.rs`；改造 `thematic_map.rs`（`political: bool` 改为按 `Mode::Geographic` / `Mode::Political` 分流管理专题状态）；改造 `resource_overlay.rs` 与 `resource_map.rs`，从静态 `mineral_lifecycle::opening()` 切到 `world.mineral_site_live_states(&scope)` 与 `world.resource_layer_entries(&scope)`（`scope = world.resource_viewer_for_player()`），并接入 `dispatch_mineral_survey` / `invest_mineral_mine`。
2. **收口矿点实时字段与诊断口边界**：在 `MineralSiteLiveState`（`resource_layers/contract.rs` / `formal_bootstrap/minerals.rs`）补齐 `working_depth`、`seam_allowance`、`extraction_at(day)` 与 `renewables` 农时只读展示字段；`formal_bootstrap/resource_query.rs` 维持纯 `DebugGlobal` 诊断定位，不作前端并行入口。
3. **政区页口径拆分**：修改 `formal_ui/gameplay/pages.rs:74-111`，按 4.3 节拆开「政区物理与人口」与「所属中心市场（经济与物流）」。
4. **解除 `ethos.rs` 下游孤岛**：按第 5 节接线 `formal_character/{pool,levers}.rs` 与 `formal_bootstrap.rs:958-1057`；同步决定 `org_core/ethos_bridge.rs` 的派系消费点（仍守 0% 物理产出红线）。
5. **收口 `extract_with_budget` 兼容语义**：核查 `formal_macro/resources.rs:593-600` 的 `extract_primary` / `extract_with_budget`（当前默认 `supplies = [0.; 2]` 在 `depth >= 1` 矿点返回 0），确认无非测试调用方后标 `#[cfg(test)]` 或显式清理。

---

## 7. 交接说明（已归档）

`feat/physical-map-slim-closure`（`f49231fc9`）已推送远端，不再需要新开「物理地图」对话。待该分支合入 `main` 并核对 CI 后，可直接删除本对话；后续变动按第 0.3 节归属分别在经济地图、军事系统、人物系统、组织系统中推进。
