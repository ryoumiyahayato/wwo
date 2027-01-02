# 统一三层组织与公司治理规格

状态：需求定稿。本文件约束组织体系收口、账本统一、`ethos.rs` 与 `StandingRoute` 对接及权限边界。

> [!CAUTION]
> **置顶执行红线**
> 1. **严禁测试**：后续施工与验收只允许静态代码审计（类型对齐、引用核对、结构与不变量核查）。绝对禁止运行测试套件、长程跑盘（D45/D90）或任何测试命令。
> 2. **不扩章程机制**：保持 [charter.rs](../rust/strategic-host/src/org_core/charter.rs) 现有 `3×3` 枚举（`Power` × `Succession` × `Distribution` + `openness`）不变。不得把玩法层差异（如议会倒阁、固定任期、军阀上位等）做成额外机制或按钮。
> 3. **不涉运力与商业玩法**：不修改运力逻辑，不新增商业玩法机制。

---

## 1. 收口目标与唯一组织总表

当前代码同时存在三套组织表和四套手拼账本前缀：

- 停用未接入主循环的孤岛 [org_v2/mod.rs](../rust/strategic-host/src/org_v2/mod.rs)。
- 停止向 [formal_organization_registration.rs](../rust/strategic-host/src/formal_organization_registration.rs) 的旧双轨结构新增平行表。
- 将 [org_core/mod.rs](../rust/strategic-host/src/org_core/mod.rs) 的 `org_core::Organizations` 从 [formal_army.rs](../rust/strategic-host/src/formal_army.rs) 内部（`ArmyBook::military_organizations`）提升至 `InitialWorld` 顶层，作为全局唯一组织注册表。
- 全链路统一使用 [market_party.rs](../rust/strategic-host/src/formal_bootstrap/market_party.rs) 中 `#[serde(transparent)]` 的 `OrgId` 作为组织身份键。

---

## 2. 五类组织三层归属（硬锁 `depth <= 3`）

在 `org_core::Kind` 中补齐 `Bank` 与 `Guild`（工会/商会/互助会），与现有政府、政党、部委、企业、军事单位、税务署、交易所共用同一 `Org` 结构。

| 组织类型 | 第 1 层（根组织） | 第 2 层（下属分部） | 第 3 层（末梢，禁止再嵌套） | 挂在 `OrgId` 名下的业务对象 |
| :--- | :--- | :--- | :--- | :--- |
| **政府** | 中央政府 / 割据政权 | 省政府 / 中央部委 | 地方税务署、海关 | 国债与税率（辖区见下文） |
| **军团** | 独立武装 / 无主叛军 | 军 / 师部（挂政府下） | 基层营 / 连算子 | `StrategicArmy`、军械与口粮仓 |
| **企业** | 独立商号 / 控股财团 | 区域子公司 | 单座工厂 / 矿场 / 店铺 | 厂房地块、排产线、`StandingRoute` |
| **银行** | 独立银行 / 央行 | 区域分行 | 地方营业点 | `CommercialBank` 存贷款账簿 |
| **行会** | 总工会 / 独立商会 | 省市分会 | 基层支部 / 会馆 | 会费救济池、成员挂靠表 |

规则：

- **独立根允许单层存在**：小厂、小银行、地方行会、独立武装直接作为第 1 层根组织存在，不强制凑满三层。
- **国库兜底字段**：国企、国有银行、正规军的 `treasury: Option<OrgId>` 指向所属中央政府 `OrgId`（亏损由国库兜底，不可私自收购）；私营与民间组织设为 `None`。
- **管辖范围与持有物分离**：
  - 实控政区（`AdminId`）保留在 `admin_state` 中，属于政府的**管辖范围**并独立展示，不列入可交易持有物清单，不参与资产买卖。
  - 业务持有物（厂房地块、`StrategicArmy`、`CommercialBank`、行会基金、`StandingRoute`）留在各自业务表中，归属外键统一为 `OrgId`。

---

## 3. 组织资金账本统一

- **单入口读写**：组织自身不存现金余额，统一通过 `ledger.org_account(org_id: &OrgId)` 访问 [formal_ledger.rs](../rust/strategic-host/src/formal_ledger.rs)。
- **标准账户命名**：1900 开局及运行期新建组织统一使用标准 `OrgId` 主账户（普通组织 `account:org:{org_id}`，政府 `account:treasury:{org_id}`）。能统一的旧开局组织前缀尽量同步统一。
- **禁止业务层手拼前缀**：移除业务代码对 `firm:private_bank:*`（[private_credit.rs](../rust/strategic-host/src/formal_finance/private_credit.rs)）、`firm:military:*`、`firm:organization_fund:*`（[funds.rs](../rust/strategic-host/src/formal_organization_registration/funds.rs)）的直接拼接。
- **旧档兼容隔离**：仅在旧存档 `restore` 兼容层映射或迁移历史别名账户，收拢于 `org_core::Holdings` 内部，不向业务层泄漏。
- **上下级划拨**：税款上缴、子公司分红统一调用 [finance.rs](../rust/strategic-host/src/org_core/finance.rs) 的 `remit()`，按母组织对子组织的 `control` 比例划转，差额留存子组织账户。

---

## 4. 章程约束（保持现有 `3×3` 结构）

保持 [charter.rs](../rust/strategic-host/src/org_core/charter.rs) 现有定义不变：

- `Power`：`Capital` / `Members` / `Command`
- `Succession`：`Inheritance` / `Election` / `Appointment`
- `Distribution`：`Dividends` / `ProfitSharing` / `Budget { law: Option<SocialLaw> }`
- `openness`：`Percent`

不扩充额外枚举档位，不增加政体拼卡或独立玩法按钮。

---

## 5. 对接 `ethos.rs` 与派系修正（`greed / zeal / gratitude`）

不修改 [ethos.rs](../rust/strategic-host/src/formal_population/ethos.rs) 的纯人口统计层，采用单向只读折算：

- **绑定驻地人口池**：每个 `OrgId` 绑定对应人口池（政府→辖区居民池，企业/银行/行会→所在地人口池，军队→`army.pool`）。对外提供 `world.org_behavior_modifiers(org_id: &OrgId)`，替代按裸 `String` 查询人口池的散乱调用。
- **底色与个人染色叠加**：
  - 驻地 `SocialBehaviorModifiers`（`civic_mobilization`、`civic_organization`、`precautionary_saving`、`mobility`）及市场消费倾向只读折算为派系 `greed` / `zeal` 底色；
  - 历史履约与救济记录累积为 `gratitude` 底色；
  - 叠加当前派系席位 [Leader](../rust/strategic-host/src/org_core/leaders.rs) 的个人 `Traits`（`greed` / `zeal` / `gratitude`）形成最终派系修正。临时领袖被替换或回收后，其个人加成同步清除，仅保留底色。
- **内部冲突正式术语**：派系按不满度与掌控度推进 `0~100%` 酝酿度，统一称为**派系运动 / 内部危机（酝酿度 `0~100%`）**。界面按组织类别映射为劳资罢工、索饷哗变、倒阁危机、割据运动等正式名称，严禁使用“要权力诉求条”等非正式称呼。满格后按 [demands.rs](../rust/strategic-host/src/org_core/demands.rs) 冻结对应比例效率或进入 `showdown` 检定。

---

## 6. `StandingRoute` 平滑过渡到 `OrgId`

针对 [logistics.rs](../rust/strategic-host/src/formal_freight/logistics.rs)：

- **归属类型切换**：将路线归属字段（`StandingRoute.owner` 与 `ShipmentRequest.organization`）由 `String` 改为 `#[serde(transparent)]` 的 `OrgId`，保持 `WWOB` 存档线格式兼容。（注：当前源码 `StandingRoute` 将组织保存在 `request.organization` 中，迁移时同步对齐字段名或保持透明序列化兼容。）
- **去个人化**：`actor_id` 退化为创建人审计字段，不再作为 `restore_standing_routes` 的存活校验前提。
- **生命周期绑定组织**：当家人更替、角色继承或组织被收购后，路线随 `OrgId` 持续运行，仅在组织 `Status::Closed` 或现任授权人手动取消时终止。

---

## 7. 任免权与玩家代理权限边界

废弃仅覆盖旧企业的 `organization_can_manage`，统一收口为 `can_act_for(actor, org_id: &OrgId, action)`。

| 权限维度 | 判定规则 |
| :--- | :--- |
| **下级任免权** | 1. `Owner::Parent` + `Succession::Appointment`（委派制）：仅**直属上一级母组织当家人**可任免；若母组织掌控度 `< 50%`，强行免职触发该子组织 `showdown`。<br>2. `Owner::Person(pid)`：拥有者直接任免。<br>3. `Succession::Election` 或 `Power::Capital`：无人工免职，按选票或出资份额更替，或经内部危机摊牌更替。 |
| **本组织当家人代理权** | 可执行本组织日常经营、排产、信贷参数、`StandingRoute` 增删、作战指令及直属下一层子组织人事。<br>**公款划入私账按 `Charter` 决定**：独资/家产独断允许直接提款入私账；股份、预算、公有制硬隔离，仅走合法薪俸与分红。 |
| **本组织在野派系头领** | 仅限交涉、争取份额与推动本派系运动酝酿；零经营与资金权，禁止动用公款、对外签约或修改 `StandingRoute`。 |
| **母组织隔层边界** | 母组织当家人仅可调整直属下一层子组织的预算/上缴比例、人事任免与挂牌出售；**禁止越过第 2 层微操第 3 层孙组织的日常业务与 `StandingRoute`**（须先兼任或收归直辖）。 |
| **异常状态冻结** | `org.status` 处于 `Reorganizing`、`Listed`、`Closed` 或 `paralyzed.is_some()` 时，冻结一切新增借贷、资产划转与路线增设。 |

---

## 8. 审计交付要求（严禁运行测试）

施工方提交改动时，仅执行并回报以下静态审计项：

1. 全仓确认无新增 `org_v2` 调用及旧双轨表扩充，确认 `org_core::Organizations` 为唯一顶层注册表。
2. 全仓检索并核销业务层手拼的 `firm:private_bank:*`、`firm:military:*`、`firm:organization_fund:*` 字符串，仅允许留存旧档 `restore` 兼容路径。
3. 核对 `depth <= 3`、辖区（`AdminId`）未混入资产清单、`Charter` 保持原 `3×3` 枚举未扩按钮。
4. 核对 `StandingRoute` 序列化兼容性与 `actor_id` 解耦、`ethos.rs` 只读折算未改动人口统计层、`can_act_for` 全链路覆盖五条权限边界。
5. **不得执行任何测试、跑盘或验证脚本。**
