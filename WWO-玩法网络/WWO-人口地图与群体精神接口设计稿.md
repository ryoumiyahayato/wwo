> **已合并**：人口地图与资源地图已合并为统一标准，请以 [WWO-物理地图统一标准与接口设计稿.md](WWO-物理地图统一标准与接口设计稿.md) 为准。本稿仅作历史对照保留。

# WWO 人口地图与群体精神接口设计稿

状态：实现契约与第三方审查基准（未施工）。  
适用代码基线：`rust/strategic-host/src/`（当前正式本地工作树 `wwo-population-foundation-v32`，对齐已合入的 `district_natural_traits` 与 P73-A `markets/alignment.rs`）。

---

## 1. 文档定位与硬性红线

本设计定义两件事的接口契约与审查边界：

1. **模拟领域**：人口池上的群体精神特质、消费偏好权重与按月地域同化。
2. **地图表现**：复用现有专题图管线的人口三子图层只读投影与政区页读数对齐。

以下七条为硬性红线，违反任一条即不予通过：

1. **严禁物理产出或工时效率 Buff**。群体精神与特质只允许影响**消费偏好权重**与**社会组织、经济习惯、动员响应行为**。禁止以任何形式乘算农田单产、工厂物理产能、工时产出效率或武器杀伤力。
2. **严禁硬编码民族、教派或派系剧本**。不按 `民族 × 宗教 × 阶层` 拆分 `Population::pools`，不编写逐民族或逐教派规则表。
3. **全整数万分比与确定性月结**。所有特质值、消费权重、同化速率和空间份额均使用整数万分比（`Bp(u16)`、`WeightBp(u16)`、`i16`）。严禁跨月浮点累计。结算与混合按有序键（`BTreeMap`、升序 `pool_id`、升序 `AdminId`）执行，保证跨平台与 WWOB 存档回放逐字节一致。
4. **模拟数据与地图表现彻底解耦**。`formal_population` 不得引入 UI、RGBA、相机或屏幕坐标。`thematic_overlays` 与 `thematic_map` 严格只读，按日/月缓存，绝不反写模拟状态。
5. **地图架构红线**。不新增第 5 个 `ui::Mode`，不修改 `globe.wgsl` 绑定槽，不新增局部二进制补丁。复用 `thematic_map.rs` 现有 `ADMIN_PALETTE_ROW_BYTES`（`bits 18..20` 标志位与 `row[12..16]` RGBA）。跨国功能验收排除法国后须在至少三个大洲实测有效。
6. **三类空间人口口径强制分离**。政区常住人口（直属普查 vs 土地权重分摊）、单列城镇参考环、中心市场服务人口分别存储与展示。未知维度保持 `None`（“资料未覆盖”），严禁补零。10 个无经济主体区（`9505–9511, 9513–9515`）固定涂 `NO_DATA_RGBA`。
7. **核心 Buff 轴数值暂不封死**。本阶段仅落地可扩展骨架与中性占位（特质默认 `5_000`，消费权重默认 `10_000`）。具体启用哪些轴及平衡数值留待后续单独评审。

---

## 2. 总体分层架构

```text
┌──────────────────────────────────────────────────────────────────────┐
│ 1. 模拟领域层（确定性整数月结，进存档，无 UI / 颜色 / 坐标）             │
│    formal_population/{mod.rs, native.rs, ethos.rs}                   │
│    - 人数与客观结构：复用既有 Population                              │
│    - 群体精神与消费权重：PopulationEthosState（按月向区域目标收敛）     │
└─────────────────────────────────┬────────────────────────────────────┘
                                  │ 只读查询（纯权重 / 行为修正，禁反写）
         ┌────────────────────────┴────────────────────────┐
         ▼                                                 ▼
┌─────────────────────────────────────┐   ┌─────────────────────────────────────┐
│ 2. 下游消费接口（窄接口，解耦）        │   │ 3. 地图表现层（只读投影，按日缓存）   │
│  - ConsumptionWeightSource          │   │  - thematic_overlays/population.rs  │
│  - SocialBehaviorModifiers          │   │  - thematic_overlays.rs             │
│  - InitialWorld 只读查询方法         │   │  - thematic_map.rs (复用调色板槽)    │
│  [类型层不存在任何物理产出/效率字段]  │   │  - formal_ui/gameplay/pages.rs      │
└─────────────────────────────────────┘   └─────────────────────────────────────┘
```

---

## 3. 第一部分：模拟领域数据结构与确定性算子

新增模块：`rust/strategic-host/src/formal_population/ethos.rs`。

### 3.1 整数原语

```rust
/// 比例、强度、同化速率：严格限定 0..=10_000（万分比）。
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bp(u16);

impl Bp {
    pub const ZERO: Self = Self(0);
    pub const NEUTRAL: Self = Self(5_000);
    pub const MAX: Self = Self(10_000);

    pub fn new(value: u16) -> io::Result<Self> {
        if value > 10_000 {
            return Err(invalid("basis points out of 0..=10000"));
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u16 { self.0 }
}

/// 商品消费权重：0 = 禁忌，10_000 = 中性，上限 30_000（3.0x）。
/// 与 Bp 独立，防止与 0..=10_000 比例语义混淆。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WeightBp(u16);

impl WeightBp {
    pub const TABOO: Self = Self(0);
    pub const NEUTRAL: Self = Self(10_000);
    pub const MAX: Self = Self(30_000);

    pub fn new(value: u16) -> io::Result<Self> {
        if value > 30_000 {
            return Err(invalid("consumption weight out of 0..=30000"));
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u16 { self.0 }
}
```

反序列化时必须校验上界（拒绝越界值），不得静默截断。

### 3.2 可扩展行为特质轴与稀疏档案

```rust
/// 群体精神/特质轴（初版可扩展槽位；具体启用列表与数值后续另行评审）。
/// 红线：只允许社会组织、经济习惯与动员行为，禁止加入任何物理产出/工时效率项。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialTraitAxis {
    // 对应 org_core::Traits { greed, zeal, gratitude }（映射为 bp / 100）
    FactionGreed,         // 趋利 / 可收买倾向
    FactionZeal,          // 信念强度 / 抗压与死战倾向
    FactionGratitude,     // 守诺 / 建制服从倾向

    // 社会组织与经济行为槽位
    CollectiveBargaining, // 集体议价 / 罢工倾向
    OrgCohesion,          // 组织凝聚力
    MobilizationResponse, // 动员响应速度（逃避征募的反面）
    SavingsBuffer,        // 预防性储蓄与自留意愿
    MigrationFriction,    // 安土重迁 / 跨区流动摩擦
}

/// 单个群体或区域的稀疏整数档案。
/// 未出现的键默认取中性值（特质 5_000，消费权重 10_000），减少存档体积。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EthosProfile {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub traits: BTreeMap<SocialTraitAxis, Bp>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub consumption_weights: BTreeMap<String, WeightBp>,
}
```

### 3.3 模拟状态与存档挂载

```rust
/// 挂在 Population 内部，随存档保存。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PopulationEthosState {
    /// 键与 Population::pools 完全一致；不另拆民族/宗教子池。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_pool: BTreeMap<String, EthosProfile>,
    /// 上一次完成月结同化的世界月序号，用于防止重入或漏结。
    #[serde(default)]
    pub last_settled_month: i64,
}
```

存档兼容约束（`formal_population/native.rs`）：

- `PopulationSnapshot` 使用 `#[serde(deny_unknown_fields)]`。新增字段必须标注：
  ```rust
  #[serde(default, skip_serializing_if = "Option::is_none")]
  ethos: Option<PopulationEthosState>,
  ```
- 读入旧存档且 `ethos == None` 时，按全中性 `PopulationEthosState::default()` 恢复，不破坏已有存档。
- 回写时若 `by_pool` 为空且 `last_settled_month == 0`，保持 `None`（跳过序列化），保证未启用阶段对既有存档字节零扰动。

### 3.4 地域目标精神推导（纯函数，不进存档）

```rust
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegionalEthosTarget {
    pub profile: EthosProfile,
    /// 本月向目标收敛速率（0..=10_000 bp，如 50 = 0.50%/月）。
    pub assimilation_rate_bp: Bp,
}

/// 由不可变 L0 地理（district_natural_traits.rs）+ 当期真实统计占比推导。
/// 禁止读取玩家选项、民族名称字符串或写死国别特判。
pub trait RegionalEthosRule {
    fn compute_target(
        &self,
        admin_id: AdminId,
        natural: Option<&DistrictNaturalTraits>,
        urban_share_bp: Bp,
        literacy_bp: Bp,
        primary_sector_bp: Bp,    // 农牧渔占比
        industrial_sector_bp: Bp, // 采掘制造运输占比
    ) -> RegionalEthosTarget;
}
```

首阶段可提供默认中性实现 `NeutralEthosRule`（返回空 `EthosProfile` 与 `Bp::ZERO` 速率），确保管线先跑通、轴数值后续填表。

### 3.5 确定性整数月结与迁移混合

1. **单步收敛算子**（零浮点、不越界）：

```rust
/// 向下截断的整数收敛步。
/// 当 diff > 0 且 diff * rate_bp < 10_000 时 delta = 0（不产生人工 1 bp 抖动）。
/// 如后续需要极慢速长期收敛，另行显式引入整数余数累加器，不得改用 f64。
pub const fn integer_converge_u16(current: u16, target: u16, rate_bp: Bp) -> u16 {
    if current == target || rate_bp.get() == 0 {
        return current;
    }
    let diff = current.abs_diff(target) as u32;
    let delta = ((diff * rate_bp.get() as u32) / 10_000) as u16;
    if target > current {
        current.saturating_add(delta)
    } else {
        current.saturating_sub(delta)
    }
}
```

2. **迁移抵达加权混合**（`u128` 整数精确运算）：

```rust
/// 按原有人数与迁入人数加权平均（遍历两表键并集，顺序由 BTreeMap 固定）。
/// 算式：((dest_val as u128 * dest_people as u128) + (in_val as u128 * incoming_people as u128))
///       / (dest_people as u128 + incoming_people as u128)
/// 计算后若结果等于中性值（5_000 / 10_000），从稀疏映射中移除该键。
pub fn blend_on_arrival(
    dest: &mut EthosProfile,
    dest_people: u64,
    incoming: &EthosProfile,
    incoming_people: u64,
);
```

- `dest_people + incoming_people == 0` 时直接返回，不除零。
- 迁出人口不修改原池 `EthosProfile`（视为同质池抽样）。

3. **调用时机**：
   - 月结同化：仅在 `formal_population` 月度结转处、以 `month_index > state.last_settled_month` 为门控执行一次；按 `by_pool` 键升序遍历；完成后写入 `last_settled_month = month_index`。
   - 迁移混合：仅在 `Population` 人口转移生效（抵达）时调用 `blend_on_arrival`。
   - 每日结算、每帧渲染与 UI 刷新均不触发同化或混合。

---

## 4. 第二部分：下游只读消费接口

下游模块不直接访问 `PopulationEthosState`，仅通过以下窄接口读取。

### 4.1 消费权重桥接

```rust
/// 仅改变家庭需求篮子的相对商品权重，总热量底线仍在 households.rs / needs.rs。
/// 禁忌（WeightBp::TABOO = 0）沿用现有 needs.rs 等热值/等重替代逻辑。
pub trait ConsumptionWeightSource {
    fn commodity_weight_bp(&self, pool: &str, commodity_id: &str) -> WeightBp;
}
```

接入位置：`formal_population/profiles.rs::ConsumptionPreferences` 与 `formal_population/needs.rs`。不改变 `physical_output` 或 `annual_labor_hours`。

### 4.2 社会组织与行为修正

```rust
/// 纯整数行为修正视图。与 org_core 解耦，避免跨分支强依赖。
/// 当 org_core 合入时，三项 faction_*_bp 通过 `bp.get() / 100` 映射到
/// org_core::Traits { greed, zeal, gratitude }（0..=100）。
/// 红线：禁止在本结构体中新增 labor_efficiency / yield_multiplier / output_bonus 等字段。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct SocialBehaviorModifiers {
    pub faction_greed_bp: Bp,
    pub faction_zeal_bp: Bp,
    pub faction_gratitude_bp: Bp,
    pub bargaining_propensity_bp: Bp,
    pub org_cohesion_bp: Bp,
    pub mobilization_response_bp: Bp,
    pub savings_buffer_bp: Bp,
    pub migration_friction_bp: Bp,
}
```

### 4.3 `InitialWorld` 统一只读入口

```rust
impl InitialWorld {
    /// 按 P73-A 守恒份额聚合某二级政区的居民社会行为修正。
    /// 无有效经济主体或无绑定人口池时返回 None。
    pub fn district_social_modifiers(&self, id: AdminId) -> Option<SocialBehaviorModifiers>;

    /// 读取指定人口池的稀疏消费权重映射。
    pub fn pool_consumption_weights(&self, pool: &str) -> Option<&BTreeMap<String, WeightBp>>;

    /// 统一只读政区人口读数（供地图表现与左侧 Desk 政区页共用，杜绝两套口径）。
    pub fn district_population_readout(&self, id: AdminId) -> DistrictPopulationOverlay;
}
```

---

## 5. 第三部分：地图表现层与 UI 投影设计

### 5.1 空间口径枚举与单政区只读行

新增模块：`rust/strategic-host/src/thematic_overlays/population.rs`。

```rust
/// 空间人口口径标签，禁止将市场覆盖人口冒充本区常住人口。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PopulationScopeKind {
    DirectCensus,      // 二级政区 1:1 命中叶池
    LandWeightedShare, // 父池按 P73-A 物理土地权重守恒分摊
    Unmapped,          // 无经济主体 / 资料未覆盖（涂 NO_DATA_RGBA）
}

#[derive(Clone, Debug, Serialize)]
pub struct DistrictPopulationOverlay {
    pub admin_id: AdminId,
    pub scope_kind: PopulationScopeKind,

    // 1. 人口数字本体
    pub residents: Option<u64>,
    pub density_per_km2_tenths: Option<u32>, // 十分之一人/km²（整数）
    pub net_change_30d_bp: Option<i16>,      // 近 30 日净变动万分比

    // 2. 客观结构（None 表示未观测，绝不补零）
    pub male_share_bp: Option<Bp>,
    pub working_age_bp: Option<Bp>,          // 18–64 岁占比
    pub literacy_bp: Option<Bp>,
    pub urban_share_bp: Option<Bp>,
    pub class_shares_bp: Option<[Bp; 4]>,    // [体力, 小农, 受薪, 业主]

    // 3. 需求兑现与所属市场（与本区人数明确分离）
    pub market_name_zh: String,
    pub market_residents: Option<u64>,       // 显式标为“市场服务人口”
    pub food_shortage_bp: Option<Bp>,        // 物理/热量缺口
    pub unpaid_wage_pressure_bp: Option<Bp>, // 现金/欠薪压力（区分缺货 vs 缺钱）

    // 4. 群体精神与主义（只读投影）
    pub dominant_ideology: Option<Ideology>, // 复用 formal_bootstrap::ideology::Ideology
    pub modifiers: Option<SocialBehaviorModifiers>,
    pub top_preferred_goods: Vec<(String, WeightBp)>, // 最多前 3 项显著偏爱/禁忌

    // 5. 预计算调色板颜色（供 apply_palette 直接写 row[12..16]）
    pub density_rgba: [f32; 4],
    pub livelihood_rgba: [f32; 4],
    pub ethos_rgba: [f32; 4],
    pub crisis_flag: bool, // 仅饥荒超额死亡或大规模外逃时置位（复用 CRISIS 斜纹）
}
```

### 5.2 专题图层枚举扩展（`thematic_overlays.rs`）

在现有 `ThematicLayer`（当前含 `Unrest`、`MarketCapacity`）上新增三项：

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum ThematicLayer {
    Unrest,
    MarketCapacity,
    PopulationDensity,    // 人数、密度、单列城市环、近 30 日增减
    PopulationLivelihood, // 客观结构 + 消费兑现/缺口（区分缺货与缺钱）
    PopulationEthos,      // 区域文化精神/主义、居民派系性格与消费偏好
}
```

挂载到既有 `ui.rs::Mode`（不增第 5 主图）：

| 主图模式 (`ui::Mode`) | 可切换专题层 (`ThematicLayer`) |
|---|---|
| `Mode::Political` | `Unrest`、`PopulationDensity`、`PopulationLivelihood`、`PopulationEthos` |
| `Mode::Economic` | `MarketCapacity`、`PopulationLivelihood`（可选 `PopulationDensity`） |
| `Mode::Geographic` / `Mode::Military` | 不挂载人口底色层 |

### 5.3 渲染、缓存与 UI 联动

1. **调色板写入**：复用 `thematic_map.rs` 既有标志位（`THEMATIC = 1 << 18`、`CRISIS = 1 << 19`、`HEAT = 1 << 20`）与 `row[12..16]` RGBA。不改动 `globe.wgsl` 绑定槽与 `display` 高字节 / `occupation` 低位。
2. **屏幕叠加标记**：
   - 单列城市人口圆环：仅在存在独立城市人口池或历史城市参考记录时绘制，严禁把市场覆盖人口画成市区圆环。
   - 迁徙流线：基于在途迁移或近 30 日净流向绘制，受缩放级别预算裁剪。
3. **缓存策略**：继续复用 `ThematicOverlayCache` 的 `(day, world_ptr, generation)` 戳记。镜头移动、悬停、切换人口子图层不触发全图重算。全图冷投影预算保持 `FULL_MAP_BUDGET_MS`（Release ≤ `250 ms`）。
4. **左侧 `Desk` 政区页**（`formal_ui/gameplay/pages.rs:87-96`）：将裸查 `population_total(&region.id)` 替换为 `district_population_readout(id)`，分两行明确展示：
   - 本区常住人口（附口径标签：直属普查 / 土地权重分摊 / 资料未覆盖）；
   - 所属市场服务人口（附市场名称）。
5. **未定位余额与未覆盖区**：无法落到二级政区的全国未定位根余额只在国家总览单独列出，不摊入首都。10 个无经济主体区（`9505–9511, 9513–9515`）固定显示 `NO_DATA_RGBA`。

---

## 6. 代码落点与风险注意

| 模块层级 | 文件路径（相对 `rust/strategic-host/src/`） | 改动内容 | 关键风险 |
|---|---|---|---|
| 模拟领域（新增） | `formal_population/ethos.rs` | `Bp`、`WeightBp`、`SocialTraitAxis`、`EthosProfile`、`PopulationEthosState`、`RegionalEthosRule`、`integer_converge_u16`、`blend_on_arrival` | 严禁使用 `f32`/`f64`；校验上界与除零 |
| 存档与月结 | `formal_population/native.rs`、`formal_population.rs` | `PopulationSnapshot` 新增可选 `ethos` 字段；月结入口与 `apply_transfer` 调用混合 | `#[serde(deny_unknown_fields)]` 须兼容无 `ethos` 的旧存档 |
| 下游只读桥 | `formal_population/profiles.rs`、`formal_bootstrap/population_lookup.rs` | 接入 `ConsumptionWeightSource`；导出 `district_social_modifiers`、`district_population_readout` | 不得侵入 `org_core` 私有结构；按 P73-A 守恒份额聚合 |
| 专题投影（新增） | `thematic_overlays/population.rs` | 生成 `Vec<DistrictPopulationOverlay>` 与颜色映射、城市环/流线输入 | 缺失观测保持 `None`，不得补零；耗时 ≤ `250 ms`（Release） |
| 专题入口与 UI | `thematic_overlays.rs`、`thematic_map.rs`、`formal_ui/gameplay/pages.rs` | 扩充 `ThematicLayer` 3 项；右上面板按钮/图例/悬停卡；左侧政区页统一口径 | 不改 `globe.wgsl` 绑定槽；不增第 5 `ui::Mode`；镜头移动不脏缓存 |

实施顺序建议：

1. **阶段 A（骨架）**：落地 `ethos.rs`（含 `NeutralEthosRule`）+ `PopulationSnapshot` 兼容字段 + 单元测试。
2. **阶段 B（投影）**：落地 `thematic_overlays/population.rs` + `thematic_map.rs` 人口三子图层 + `pages.rs` 政区页口径对齐。
3. **阶段 C（接线）**：待核心 Buff 轴与区域推导数值评审敲定后，再替换 `NeutralEthosRule` 并接通下游 `ConsumptionWeightSource` 与 `org_core`。

---

## 7. 第三方审查与验收核对清单

审查时按以下条目逐项核对（通过 / 不通过）：

1. **无物理产出 Buff**：`ethos.rs`、`SocialBehaviorModifiers` 及全部调用处不存在农田单产、工厂产能、工时效率或战斗杀伤力修正。
2. **无硬编码民族/教派剧本**：未按民族或教派拆分 `Population::pools`，无逐民族/逐教派定制分支。
3. **全整数确定性**：`ethos.rs` 中无 `f32`/`f64` 状态字段或累计运算；容器使用有序 `BTreeMap`；`Bp`/`WeightBp` 反序列化校验上界。
4. **收束与混合边界安全**：`integer_converge_u16` 不越过目标值、`rate_bp == 0` 保持原值；`blend_on_arrival` 使用 `u128` 防溢出、人数和为 0 不除零、回归中性值时移除键。
5. **存档向后兼容与回放一致**：无 `ethos` 字段的旧存档可正常读取；启用中性占位时不改变既有模拟数值；WWOB 回放逐字节一致。
6. **模拟与表现解耦**：`formal_population` 无 UI/颜色/相机依赖；`thematic_overlays`/`thematic_map` 对 `InitialWorld` 只读；镜头移动与悬停不触发 `ThematicOverlayCache` 重建。
7. **地图架构红线**：`ui::Mode` 仍为 4 项；`globe.wgsl` 绑定槽未增加；调色板标志位未破坏 `display` 高字节和 `occupation` 位。
8. **三类人口口径分离**：地图悬停与左侧 `Desk` 政区页均能区分“本区常住人口（含口径标签）”“单列城镇参考环”与“市场服务人口”；10 个无经济主体区涂 `NO_DATA_RGBA`。
9. **缺失值诚实披露**：未观测维度保持 `None` 并显示“资料未覆盖”，未补零。
10. **跨大洲实测（排除法国）**：至少在 3 个大洲（如东亚清朝/日本、北美美国、欧洲/西亚德国/奥斯曼）验证口径、底色、悬停与无溢出。
11. **局部检查范围**：仅运行与本次改动相关的局部编译与定向测试；未运行全仓回归或自造门禁脚本。
