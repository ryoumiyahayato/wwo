# WWO 军事地图与战线补给接口设计稿

状态：实现契约与施工基准（未施工，本轮不改任何 Git 工作树）。
适用代码基线：`D:\programs\WWO\wwo-population-foundation-v32`（提交 `ee2824d7e`）。
对齐规格：[ECONOMIC_LOGISTICS_MAP_SPEC.md](file:///d:/programs/WWO/wwo-population-foundation-v32/docs/ECONOMIC_LOGISTICS_MAP_SPEC.md)、[WWO-人口地图与群体精神接口设计稿.md](file:///d:/programs/WWO/WWO-玩法网络/WWO-人口地图与群体精神接口设计稿.md)。

---

## 1. 文档定位与硬性红线

本文档定义底栏罗盘第 3 模式「军事」（`Mode::Military`）的数据契约、模块接线与存档约束，补齐经济物流地图之后的军事地图与战线补给规格。

以下 5 条为硬性红线：

1. **不增新 `ui::Mode`，不改 `globe.wgsl`。** 复用现有 `Mode::Military`（索引 `3`）及 `globe.wgsl:2571` 既有 `view.settings.y > 2.5` 球面军事格网；走廊、载具与兵牌全部走 `transport_scene.rs`、`freight_overlay.rs`、`staff_map.rs`。
2. **唯一通用地图抽象 `Node + Edge + Flow`。** 军事与经济共享同一套 `TransportNode`、`TransportSegment`、`ServiceCapacity` 运力槽，军运与民商抢同一条铁路和海运容量，不另建第二套军事地图快照。
3. **零魔法补给、零瞬移补兵。** 砍掉 `supply.rs::procurement_sources` 跨城隔空提货与 `reinforce_army` 零路费瞬移；跨站军需走真实 `FreightLot`，跨站征补兵走真实客运预约并实扣国库路费。
4. **存档只存当前状态，禁攒每日字符串流水。** 统计士兵欠饷改为军团定长状态整数（`unpaid_wages_centimes` 与 `arrears_days`），严禁每日向 `WageClaims` 插入字符串欠条；在途运兵与吃空的军需 `FreightLot` 完结即删；翻省后立即清空 `AdminState.occupied_sites`。
5. **严格系统边界。** 军事只写政区 `contested`、`occupied_sites`、`controlling_government_org_id` 与锁扣 `ServiceRoster` 兵役人口；不管工厂工时内部计算，不管前端美术风格与文书皮肤。

---

## 2. 现有代码盘点与三处地图门控放行

以下路径均位于 `D:\programs\WWO\wwo-population-foundation-v32\rust\strategic-host\src\`。

### 2.1 三处门控放行与口径扩展

| 现有文件与位置 | 现状 | 改动契约 |
| :--- | :--- | :--- |
| [compass.rs:7-11](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_ui/compass.rs#L7-L11) | 第 3 枚印章已定义为 `(Mode::Military, 0.77, "军事", "Military")` | 不改。 |
| [globe.wgsl:2571](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/globe.wgsl#L2571) | `view.settings.y > 2.5 && view.map_style.w > 0.` 已支持自然地形底图与 `50 / 25 / 5 km` 球面格网 | 不改。 |
| [ui.rs:18](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/ui.rs#L18) | `transport_overlay` 仅放行 `Political \| Economic` | 改为 `matches!(self, Self::Political \| Self::Economic \| Self::Military)`。 |
| [transport_scene.rs:889](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/transport_scene.rs#L889) | `Mode::Military => false` 拦截全部节点与通道 | 放行铁路干线、港口与存在军运预约或封锁状态的通道节点。 |
| [host.rs:1310-1319](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/host.rs#L1310-L1319) | `freight_visible` 仅对 `Mode::Economic` 打开 | `Mode::Military` 同步开启，但只喂入 `CorridorLens::Military` 过滤后的快照，再叠加 `staff_map::Layer` 的兵牌、双色战线与港口封锁弧线。 |
| [logistics.rs:12-60](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight/logistics.rs#L12-L60) | `LogisticsQuery` 只有 `good: Option<&'a str>` | 新增 `CorridorLens<'a>` 枚举，统一收口商业、单品与军事三种投影口径。 |

```rust
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CorridorLens<'a> {
    #[default]
    Commercial,
    SingleGood(&'a str),
    /// 底栏罗盘第 3 模式「军事」：只投影兵站/据点 Node、战略走廊 Edge、军需货批与运兵 Flow
    Military,
}
```

### 2.2 `Mode::Military` 下的 `Node + Edge + Flow` 映射与可见性

| 复用图元 | 数据来源（零新渲染器） | `ViewerScope::Player` 可见范围 | `ViewerScope::DebugGlobal` 可见范围 |
| :--- | :--- | :--- | :--- |
| **`Node`（兵站 / 据点）** | `TransportNode` + [board.rs:24-31](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/board.rs#L24-L31) `Sites` 注册的 `5×5 km` 据点与港口（聚落、港站、要塞、租界） | 己方与盟友节点显示：可征召壮丁数、基地军火仓 `armies.depots`、到站待领军需货批；敌方节点仅显示公开港口与据点状态。 | 全部节点。 |
| **`Edge`（投送走廊）** | `TransportSegment`（沿用 `transport_ribbons` 贴地丝带） | 运力槽占用（`moving_slots + booked_slots` 对比 `capacity_slots`）；通断状态区分畅通、治安漏损限流（`Restricted`）、战线切断或海军封锁（`Blocked`）。 | 全部走廊真实负荷与阻断原因。 |
| **`Flow`（在途军运）** | [freight_overlay.rs](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/freight_overlay.rs) 载具簇，过滤军需 `FreightLot`（`consignee_army.is_some()`）与在途新兵预约 `TroopTransit` | 仅显示本人统帅或所属政权的在途军需与运兵车船。 | 全球全部在途军运流。 |

---

## 3. 四大核心模块代码契约

### 3.1 兵员征召（接入 `CivicMobilization`，实扣人口池与路费）

**基线缺口**：
1. [exhaustion.rs:47-51](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/exhaustion.rs#L47-L51) 的 `recruitment_response_bp` 未读取 [ethos.rs:73](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_population/ethos.rs#L73) 已合入的 `SocialTraitAxis::CivicMobilization`（人口设计稿中称 `MobilizationResponse`）。
2. [condition.rs:513](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/condition.rs#L513) 的 `reinforce_army` 让前线军团直接从老家人口池扣人入伍，零路费、零耗时、瞬移到位。

**目标契约**：

1. **动员响应率整数合成**（改 [exhaustion.rs:47](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/exhaustion.rs#L47)）：
   - 全整数万分比计算，零浮点。
   - 中性 `CivicMobilization = 5_000` 时响应率不变；低于中性按比例降低动员率，高于中性按比例提高，上限钳在 `10_000`。

```rust
pub fn recruitment_response_bp(&self, owner: &str, district: AdminId, pool: &str) -> u16 {
    let exhaustion = self.war_exhaustion(owner).map_or(0, |w| w.war_exhaustion)
        .max(self.district_war_effects(district).map_or(0, |w| w.war_exhaustion));
    let base = 10_000u32.saturating_sub(u32::from(exhaustion) * 3 / 4);
    let ethos_bp = self.population.ethos_profile(pool)
        .map_or(5_000, |p| p.axis(SocialTraitAxis::CivicMobilization).get());
    ((base * (5_000 + u32::from(ethos_bp))) / 10_000).min(10_000) as u16
}
```

2. **在途征补兵结构**（挂入 [formal_army.rs:107](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army.rs#L107) `ArmyBook`）：

```rust
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TroopTransit {
    pub reservation_id: u64, // 对应 transport::Operations 真实客运预约
    pub army_id: String,
    pub members: u32,
}
// ArmyBook 新增：
// #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
// troop_transits: BTreeMap<u64, TroopTransit>,
```

3. **下单与结清流程 `dispatch_reinforcement(owner, army_id, from_place, members)`**：
   - 校验 `from_place` 所属 `AdminId` 受 `owner` 实控且非占领、非争议态（复用 [formal_freight.rs:1795](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight.rs#L1795) `registration_allows_recruitment`）。
   - 按 `recruitment_response_bp` 从 `pool` 抽取 18–64 岁未占用队列，调用 `ServiceRoster::enlist_cohort` 立即锁扣兵役名册（后续人口系统自动扣减可用工时，军事侧不干预工时计算）。
   - **同站补兵**（`from_place` 与军团同处一个 `5 km` 格）：零路费、零耗时，直接并入 `army.strength` 并按新老人数加权冲淡 `condition.organization_bp`。
   - **异地补兵**：先调 `transport.quote_service(&from_node, &to_node, ModeSet::ALL, members, now, Traffic::Passenger)` 占用真实火车/轮船座位槽 → 从 `owner` 国库 `treasury_account` 调 `ledger.transfer` 实扣 `plan.fare_centimes()` 至 `TRANSPORT_ACCOUNT` → 现金不足或线路封锁时直接拒单且不锁人口 → 成功则写入 `troop_transits`。
   - **到站销账**：`transport.completed(res_id)` 到达时，将 `members` 并入 `army.strength`、加权冲淡 `condition.organization_bp`，调 `transport.finish(res_id)` 并立即执行 `troop_transits.remove(&res_id)`；空表跳过序列化，零历史残留。

---

### 3.2 军需补给线（真实 `FreightLot` 货批 + `StandingRoute` + 过境漏损）

**基线缺口**：
1. [ordnance.rs:180](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/ordnance.rs#L180) 调 [supply.rs:426](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/supply.rs#L426) `procurement_sources`，跨省连通后可直接从后方 4 座城市零运费、零耗时、零运力占用地隔空买货。
2. [formal_freight.rs:1653](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight.rs#L1653) `dispatch_army_allocation` 走的是 `MacroEconomy::Shipment` 旁路与独立 `army_orders` 表，未收拢到 `FreightLot`。

**目标契约**：

1. **锁死本地提货**（改 [supply.rs:426](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/supply.rs#L426)）：
   - `procurement_sources` 只返回军团当前脚下所在节点（同一市场中心或同一友方车站）。当地无现货即无货可买，跨城物资必须走真实货批运送。
2. **复用 `FreightLot`**（改 [formal_freight.rs:56-75](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight.rs#L56-L75)）：
   - 在现有 `FreightLot` 上仅增一个可选字段（民商货批保持 `None`，序列化零额外字节）：

```rust
#[serde(default, skip_serializing_if = "Option::is_none")]
pub consignee_army: Option<String>,
```

3. **发运与常设补给线**：
   - 货源二选一：从后方国家军火库 `armies.depots` 调拨（货款为 0），或在后方工业城调既有 `buy_organization_freight` 实扣国库现金购买 `MILITARY_GOODS` 与 `STAPLES` 军粮。
   - 运输统一调用 `transport.quote_service(&from_node, &to_node, modes, mass_slots, now, Traffic::PriorityFreight)`（沿用 [transport/operations.rs:100-152](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/transport/operations.rs#L100-L152) 既有 `cargo_limit` 运力池），实扣国库运费 `freight_centimes`，生成 `consignee_army = Some(army_id)` 的 `FreightLot`。
   - 自动补给线直接复用 [logistics.rs:128](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight/logistics.rs#L128) 既有 `StandingRoute`：每日检查目标军团随军存量低于 3 天消耗时自动发起一笔 `FreightLot`；缺钱、缺货、满载或封锁时直接落入既有 `StandingRouteStatus::{PausedNoCash, NoStock, Blocked}`，严禁赊账或凭空补货。
4. **过境游击漏损（整数万分比，按比例扣货不整车瞬断）**：
   - 货批每经过一个中间车站时，按 [formal_freight.rs:1710-1732](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_freight.rs#L1710-L1732) 既有 `underground_recipient` 整数口径比较该省公开治安驻军与「地下游击队（公开度 `< 50%`）实力 + 当地 `unrest_bp`」。
   - 驻军压不住时，按缺口整数比例算出 `leak_bp`（上限封顶 `4_000` 即 40%）：直接扣减 `lot.quantity_milli -= leaked`，其中一半作为袭击战损核销，另一半划入该省地下军团库存。
   - 若终点站已落入敌方控制，调 `transport.stop(reservation_id)` 转为 `FreightState::Interrupted { place }` 滞留中途安全站，等待改道或就地卸货。
5. **到站提货与即时销账**：
   - `FreightLot` 到站置为 `FreightState::Delivered { destination }` → 军团在 `procure_army_day` 从该批 `lot.quantity_milli` 提货扣减。
   - 一旦 `lot.quantity_milli == 0`，当场从 `FreightBook.lots` 移除该记录，不在存档保留已耗尽弹药批。

---

### 3.3 战线推进、死伤俘与过半据点翻省

1. **网格尺度门控**：
   - 基线 [board.rs:44](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/board.rs#L44) 已收拢为 `5 km` 格；同步清理宿主 [host.rs:66-68](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/host.rs#L66-L68) 残留的 `MilitaryCell::at(self.coordinates, 1)` 战术格入口。
   - `order_army_march`（[formal_army.rs:465](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army.rs#L465)）校验 `destination.size_km == 5` 时，必须命中 `Sites` 注册的 `keys` 或 `ports`（聚落、港站、要塞或租界）；荒原区域一律强制停在 `25×25 km` 格。
   - 战斗并发复用基线已改为 `BTreeMap<MilitaryCell, Contact>` 的 [formal_army.rs:123](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army.rs#L123)，不退回单场全局锁。
2. **野战死伤、溃败与合围缴械**（复用 [condition.rs:239-461](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/condition.rs#L239-L461)）：
   - `record_tactical_losses` 按既有医疗科技分拆 `killed`（调 `service.record_cohort_losses` 真扣原籍 `Population`）与 `wounded`（留在 `condition.wounded` 继续领粮待愈）。
   - 玩家角色在 `apply_named_loss` 加底线锁：当前为 `DutyCondition::Active` 时，单次致死判定强制转为 `DutyCondition::Wounded` 抬下火线（仅重伤继续滞留一线再中招才阵亡）。
   - 士气归零在 `settle_field_pair` 触发 `resolve_army_retreat(loser, winner)`：四邻有未封锁友方格则撤入；四邻皆敌且无可用未封锁港口时，`active + wounded` 全部转入 `condition.captured`，`equipment_milli` 全部移交胜方 `armies.depots`。打坏的装备直接核销，不造废铁回收。
   - 军团被打散进入溃败态且无督战队时，个人脱离部队按作战失踪释放，不写逃兵黑料。
3. **据点夺取与过半翻省**（复用 [administrative.rs:48](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/administrative.rs#L48) `AdminState.occupied_sites`）：

```rust
fn capture_stronghold(&mut self, district: AdminId, site_5km: MilitaryCell, attacker_gov: &str) {
    let total_keys = self.army_sites().unwrap().district_key_count_excluding_concessions(self, district);
    let state = Arc::make_mut(&mut self.administrative_state).get_mut(district).unwrap();
    state.occupied_sites.retain(|(cell, _)| *cell != site_5km);
    if state.controlling_government_org_id.as_deref() != Some(attacker_gov) {
        state.occupied_sites.push((site_5km, attacker_gov.to_owned()));
    }
    let taken = state.occupied_sites.iter().filter(|(_, who)| who == attacker_gov).count();
    if total_keys > 0 && taken * 2 > total_keys {
        let legal_match = state.legal_polity_id.as_deref() == self.polity_of_gov(attacker_gov);
        state.controlling_government_org_id = Some(attacker_gov.to_owned());
        state.occupation = if legal_match { Occupation::Unoccupied } else { Occupation::Occupied };
        state.occupied_sites.clear(); // 翻省后清空临时据点表，零持续存档增长
    }
}
```

   - 红蓝战线轮廓不入档，继续由 [staff_map/lines.rs:134-180](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/staff_map/lines.rs#L134-L180) 在屏幕空间按相邻交战国 `AdminState` 边界即时生成并缓存 `Mesh`。

---

### 3.4 港口封锁与陆战合围打通

1. **封锁直接映射为海运 `Edge` 断线与在途 `Flow` 折返**：
   - `NavalFleet`（[formal_navy.rs:80-114](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_navy.rs#L80-L114)）驻泊海域 `zone`、燃煤充足且取得 `SeaControl::EnemyControl` 时，穿过该 `zone` 且连接目标国港口的 `TransportMode::Shipping` 边在 `LogisticsEdge` 上置 `open = false`（地图丝带沿用 `WarningReason::NavalBlockade` 标红断线）。
   - 新商船、军需 `FreightLot`、跨海运兵 `TroopTransit` 询价一律返回 `DenyReason::Blocked`。
   - 海上已在途预约写入既有 `Reservation.intercepted_at = Some(now)`（[transport/operations.rs:167](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/transport/operations.rs#L167)），原船折返出发港转为 `FreightState::Interrupted`。
2. **修复陆战靠海港口永不合围漏洞**（改 [condition.rs:423](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/condition.rs#L423)）：
   - 现行代码：`if sites.port_at(cell) { return Ok(()); }`——只要脚下有港口，即使外海已被敌舰封死也永不投降。
   - 改为真实连通判断：

```rust
if sites.unblockaded_port_at(self, &army.government, cell) { return Ok(()); }
```

   - 只有该格港口受己方或盟方控制，且至少存在一条通往友方港口的 `TransportMode::Shipping` 边 `open == true`（未被封锁），才豁免陆上四邻合围；海陆双封死时正常触发全员转 `condition.captured` 与武器库存移交。

---

## 4. 军团纯状态欠饷改造与存档体积预算

### 4.1 砍掉统计士兵每日字符串工资欠条

现行 [organization_finance.rs:246-248](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/organization_finance.rs#L246-L248) 每日向 `WageClaims` 插入 `"work:{day}:{worker}:{job}"` 字符串 `Claim`，[formal_wages.rs:69-74](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_wages.rs#L69-L74) 对未付清记录永久保留。

**改为定长状态整数**（挂入 [condition.rs:8-23](file:///d:/programs/WWO/wwo-population-foundation-v32/rust/strategic-host/src/formal_army/condition.rs#L8-L23) `ArmyCondition`，零字符串、零每日条目）：

```rust
#[serde(default, skip_serializing_if = "is_zero_i64")]
pub unpaid_wages_centimes: i64, // 累计欠饷总额（分）
#[serde(default, skip_serializing_if = "is_zero_u16")]
pub arrears_days: u16,          // 连续欠饷天数
```

- 每日结算：按存活与伤员人数计算应付军饷 `due` → 查国库或军团独立账户可用现金 → 实付部分一次 `ledger.transfer` 打给兵源地居民户钱包；未付差额累加到 `unpaid_wages_centimes`。
- `unpaid_wages_centimes > 0` 时 `arrears_days` 饱和加一，并按比例推高军团士兵派系 `discontent`；结清即双双归零，序列化跳过。

### 4.2 存档状态增量预算（全球 20 场并发战 / 100 个军团）

| 状态字段 | 存放位置 | 单条增量 | 完结回收规则 | 并发上限预估 |
| :--- | :--- | :--- | :--- | :--- |
| 军团累计欠饷与欠饷天数 | `ArmyCondition` | 10 字节（为 0 不写） | 付清归零即跳过序列化 | `< 1 KB` |
| 在途新兵预约 `TroopTransit` | `ArmyBook.troop_transits` | 约 32 字节 / 批 | 到站并入军团当场 `remove` | 30 批在途 `< 1 KB` |
| 军需货批标识 `consignee_army` | `FreightLot` | 约 16 字节 / 批 | 提空 `quantity_milli == 0` 当场删批 | 200 批在途 `< 15 KB` |
| 省内未过半异手据点 `occupied_sites` | `AdminState`（既有字段） | 约 24 字节 / 据点 | 过半翻省或停战当场 `.clear()` | 全球前线 `< 5 KB` |
| **合计** | — | — | 全部为当前状态快照，无历史累加 | **`< 25 KB`** |

---

## 5. 分阶段实施清单（仅做局部检查）

1. **阶段一：纯状态欠饷 + `CivicMobilization` 动员响应 + 异地征补兵路费闭环**
   - 涉及文件：`formal_army/condition.rs`、`formal_army/organization_finance.rs`、`formal_army/exhaustion.rs`、`formal_army.rs`、`formal_army/condition.rs`（`reinforce_army`）。
   - 局部检查：欠饷连续 30 天不向 `WageClaims` 新增统计军团字符串欠条且结清归零；`CivicMobilization` 改变实招人数；异地补兵实扣客运座与国库路费，到站并入且 `troop_transits` 为空。
2. **阶段二：砍隔空买货 + `FreightLot.consignee_army` + `StandingRoute` 军需线 + 过境漏损**
   - 涉及文件：`formal_army/supply.rs`、`formal_army/ordnance.rs`、`formal_freight.rs`、`formal_freight/logistics.rs`。
   - 局部检查：前线远离库存节点时 `procurement_sources` 不再返回后方城市；发运军需实扣运费与 `cargo_limit` 槽位；过境低治安省按整数比例扣减并分半入地下军团库存；提空即从 `FreightBook.lots` 移除。
3. **阶段三：过半据点翻省 + 封锁合围修复 + 放开 `Mode::Military` 复用走廊**
   - 涉及文件：`formal_army/condition.rs`（line 423）、`formal_army/board.rs`、`formal_army.rs`、`ui.rs`、`transport_scene.rs`、`host.rs`、`formal_freight/logistics.rs`。
   - 局部检查：海陆双封死时正确全员投降与装备移交；未过半不翻省、过半翻省并清空 `occupied_sites`；`Mode::Military` 下可见兵站、走廊负荷与本人军运，不增 `ui::Mode`、不改 `globe.wgsl`。

---

## 6. 仍待后续专项定稿的边界项

- 战争胜利条件与和约区分「常备军（停战切低耗保留）」与「战时动员军（停战裁撤）」（待核验 `formal_army/exhaustion.rs:122` `demobilize_after_peace` 现状）。
- 单军团最低人数下限与指挥承载上限（防止拆碎兵刷格或单兵牌塞百万）。
- 盟友借道与客场市价补给结算、联军收复/占领归属规则。
- 永久要塞建筑掩体参数与 1900 年后摩托化/航空/雷达接入。
- 全仓历史日志与无界字符串集合清理（`land_battle_history`、`settled_purchase_requests`、`navy.encounters`/`shipyards`、`desertions`、`fund_orders`、`reported_armistice_expirations`、`paid_peace`、`OrganizationActivity.events`、`civic-upkeep` 28 天明细保留窗口）另立专项执行。
