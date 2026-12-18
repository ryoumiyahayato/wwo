# F6 市场 · 银行与货币／破产拍卖池｜只读投影 v1

**基准：** [08af024454eb06a3579b51eab3c8bae3aae6f789](https://github.com/ryoumiyahayato/wwo/commit/08af024454eb06a3579b51eab3c8bae3aae6f789)，即 492 联合版，不是 492-b 合流前快照。配套 [离线原型](./index.html) 不联网、不读存档、不写账。下文的 DTO 是拟议的前后端边界，不是已提供的 Rust 类型或 HTTP API。

| 标记 | 能否作为正式游戏数据 |
|---|---|
| **源** | 在该提交已找到对应字段或只读入口，沿用其时点与含义。 |
| **派生** | 由同一快照的源字段计算或联接，不建影子账本。 |
| **待接** | Build 493 需求需后端供数；基线没有等价挂牌、授信或清偿字段。不以演示数据补缺。 |

## 一、一次快照，两种读口

拟议的 `F6FinanceSnapshot` 头部：`schema_version=1`、`as_of_minute: integer`（游戏分钟，同屏共用）、`market_id: string`（选中市场）、`issuers: BankRow[]`（发行政府总览，不按选中市场重复生成）、`auction_support: "available" | "unavailable"`、`lots: AuctionLot[]`（只含该市场可揭示的挂牌）。未接拍卖源返回 `unavailable, []`，不说“没有破产工厂”；已有源但确无挂牌才是 `available, []`。离线页面内置的观察样本不冒充游戏时点。

数值约定：货币、券面、金银准备都用**价值最小单位（生丁）的整数**，不是盎司或金属实物重量；单一金额遵循 Ledger 的 [MAX_AMOUNT](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_ledger.rs#L27)。`bp` 是万分比，1 bp = 0.01 个百分点；返回整数后格式化。后端用宽整数算乘积；超出 JS 安全整数的派生量应传十进制整数字符串，不在浏览器悄悄舍入。空值用 `null` 而非 0；不把银行券面额、金属和基础货币相加成“流通总额”。

## 二、银行与货币

**读取顺序：** [banknote_issuers](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L5-L13) 按开局政府与人口经济区的登记建册，[枚举发行人](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L52-L57)，对每个政府调用 [banknote_quote(id)](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L105-L129)。它是即时只读报价；返回 None 是无报价，不等于“未发行”。字段依据 [Specie / Rating / Suspension / Quote / Issuer](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes.rs#L25-L110)：

| BankRow 字段 | 类型／来源 | 显示或约束 |
|---|---|---|
| `issuer_id`, `display_name` | string，源／派生 | 稳定的政府组织 ID；名称联接政府名册，不用国名作键。 |
| `gold_reserve`, `silver_reserve` | integer，源 | 分别取 `Quote.reserves.gold / .silver`；只含发行库，不含兑换商或持有人。 |
| `notes_outstanding` | integer，源 | `Quote.outstanding = Issuer.liability`，列名“未偿券面／流通发行余额”。不是历史累计发行。 |
| `issued_total`, `retired_total` | integer?，可选扩展 | 真实私有源为 `Issuer.issued / retired`，现有 Quote 不暴露。未加专用只读访问器前省略，不拿未偿额冒充累计发行。发行增加负债、注销减少负债，见[分录](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes.rs#L197-L217)。 |
| `gold_cover_bp` | integer?，源 | `Quote.gold_cover_bp`；未偿额>0 时为 ⌊金储备×10000／未偿额⌋。无分母为 null，文本显示“—”。可超过 100%；仅条形长度封顶。 |
| `credit_bp` | integer，源 | `FiscalStanding.credit_bp`，主权财政信用系数；与银行券评级、企业贷款评级是三件事。[财政信用](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance.rs#L425-L438)。 |
| `rating` | enum，源 | 映射 `Quote.rating`：Aaa → AAA，A/B/C 原样，Suspended → 停兑，Unissued → 未发行。以服务端为准。 |
| `suspension` | enum?，源 | `Quote.suspension`：War 战争、Deflation 通缩、Default 违约、RateShock 利率冲击、Run 挤兑；null 表示无停兑原因。 |
| `price_bp` | integer，源 | `Quote.price_bp`，**二级报价相对票面**，不是兑付能力或评级；10000 为票面平价。 |
| `recovery_target_bp`, `gap_to_target_bp` | integer / integer?，派生 | 4000；仅有分母且处于停兑时显示 `max(0,4000−gold_cover_bp)`，这是差多少**个百分点**，不是尚欠的金币数量。进度条分母是 4000，不是 10000。 |
| `recovery_mode`, `emergency_now` | enum / enum?，待投影 | `war_daily_review / mandate / not_applicable`；即时危险取内部 `currency_emergency`，与已锁定的 `Quote.suspension` 分开。若没有即时危险读口，应显示“危机解除情况未提供”，不由停兑原因倒推。 |

**评级与复兑是两套判定。** [代码](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes.rs#L215-L269) 使用整数除法：正常且有券时，`quality = floor(min(gold_cover_bp,10000) × credit_bp / 10000)`；≥9000 为 AAA，≥7500 为 A，≥5000 为 B，其余 C。停兑优先于未发行，其次才做等级判定。25% 是独立挤兑线（严格小于）；40% 是复兑金覆盖门槛（包含等号）。无未偿额时后端 `can_resume()` 不因缺分母拦截，但 UI 不画虚构的“100% 恢复”。

战争不等于全球有战事就停兑：[本土占领／港口封锁与财政压力路径](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L67-L122)。本土危机可直接触发；另一条路径必须同时**参战、财政或军饷承压、金银合计准备／未偿券面 <25%**。独立挤兑则只看黄金。即时原因优先战争、违约、挤兑、再看内部压力；已锁定原因优先显示。旧战争停兑在危险消除且达门槛后的**日结**复兑，不能看到 40% 就在前端改状态；其他停兑须满足条件并获[货币授权](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_currency/banknotes/world.rs#L131-L165)。前端不调用该写接口。

**原型验收三景：**

1. 英国 1900 正常兑付：[集成报告](https://github.com/ryoumiyahayato/wwo/blob/08af0244/docs/parts492-joint-integration.md#L39-L48)记载金 5452、银 1362、未偿 7904、金覆盖 68.97%，连续 90 日未停兑，不是历史实测储备。即使财政信用满分，券评级也只有 **B**（6897bp）；需求中的「68.97%／AAA」只能以**单列、明确标注的演示徽章**保留，不得写回实际 rating。合流前 README 的英国“战争停兑”不是本提交口径。
2. 低于 25% 的挤兑示例：有未偿券面、无更优先危险，`rating=Suspended, suspension=Run`；不是 C。若战争条件成立则可显示 War，不把两种原因合写成一个后端枚举。
3. 危险解除但距 40% 尚差一点：例如 3900bp 对 4000bp，差 1.00 个百分点、进度 97.5%；仍停兑。到线后对战争显示“待日结”、对其他原因显示“待授权”，不显示“已经复兑”。

## 三、破产拍卖池与技改贷款：可读事实和待接字段

**492 已能证明什么：** [FinancedSite / BankruptcyCase](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/private_credit.rs#L151-L237) 有厂址、经营主体、设备账值、破产日、处置收入、已收回及核销本金；[只读迭代器](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/private_credit.rs#L325-L327) 分别读贷款、厂址、案件。进入接管有[偿付和逾期判断](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/bankruptcy.rs#L7-L30)。**有破产案件不等于已挂牌，也不等于允许玩家出价。** 现有[付费接管](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/credit_world.rs#L286-L335)检查同类企业或债权人资格、部分设备与库存估值、真实资金与营运留存，不是逐日降价竞拍。另有[设备和库存变卖](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/credit_liquidation.rs#L74-L126)。设备折价、设备账值和生产效率不能互换。

| AuctionLot 字段 | 类型／状态 | 接线约定 |
|---|---|---|
| `lot_id`, `market_id`, `estate_id`, `site_id`, `firm_id`, `display_name` | string，挂牌 ID 待接；其余联接 | 案件按 `BankruptcyCase.organization` 连 `FinancedSite.organization`，读 `site/firm` 和本地交易中心；一案多厂时逐件独立 lot_id，不用国名、顺序或厂名充当主键。 |
| `original_pm` | string?，源+待冻结 | [production_method(firm)](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_enterprise/production_methods.rs#L22-L38) → [FacilityPmState.current_id()](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/tech_pm/state.rs#L219-L225) 是**当前**工艺；挂牌时抄录并冻结为原 PM，缺历史快照留 null。 |
| `wear_loss_bp`, `efficiency_bp` | integer?，源+派生 | 若 493 采用物理磨耗口径，挂牌快照抄录[AssetWear.loss_bp](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_ai/asset_depreciation.rs#L17-L49)，效率 = 10000−loss_bp（该基线磨损上限 4500bp）。这是磨损后可用产能比例，不是账面残值或当日开工率；无可信源留 null。 |
| `opening_price`, `current_ask`, `round`, `status` | integer, integer, integer, enum，待接 | 493 挂牌簿提供真实起拍价、本轮降档价、轮次与 `listed / sold / withdrawn / expired`。禁止拿案款 `proceeds` 或旧接管估值代替起价。底价、降档时间/幅度以服务端为准。 |
| `claims` | 按顺位排列的 ClaimTier[]，待接 | 每项含 `rank, class, due, expected`（后两者为生丁，股东剩余无固定 due）。拟议顺位：①税款，②银行与供应商**同层**，③工人，④厂主剩余。无实证的同层细则不由前端制定。试算不足先截断，不可从后级倒补，不可把核销额当回款。 |
| `bid_allowed`, `unavailable_reason` | bool, string?，待接 | 后端给资格；过期或已成交禁投。在此独立 HTML 内，合法整额出价 ≥ 当前挂牌价才做**本地演示**；不代表已买下工厂、不冻结钱，也不是真实可用授信。 |

**清偿不冒充已实现：** 492 的 [distribute_estate](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/bankruptcy.rs#L33-L52) 是先按债权比例付贷款本金、再付利息；[余款归股权](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/credit_resolution.rs#L278-L305) 还有未决贷款与权属校验。它们不是 493 的四级拍卖清偿 API。预览按**本次可分配净额**逐级计算；同级可先显示小计，税／二级债权／工资任一级未足额时厂主只可显示 0。当同级拆分或费用不明时显示“待核”，不显示虚假的逐户到账数。

**技改贷款附注（不增加第三个页签、不在 F6 放款）：** 当前 [LoanOrder / EnterpriseLoan](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_finance/private_credit.rs#L76-L122) 有 `id,lender,borrower,principal,annual_rate_bp,period_days,periods` 及 `remaining_principal,closed`；`LoanPurpose` 只有 `Expansion` 和 `WorkingCapital`。不能把任意扩产贷贴成技改贷，更不能把银行券、未批贷款视为可用拍款。直接技改仍凭真实可用现金，保护未付工资和其他厂址结余；扣改造费后设备＋开机燃料须买得起，计运费、税和运输等待后的三年净收益须为正，见[一手审计](https://github.com/ryoumiyahayato/wwo/blob/08af0244/docs/parts492-joint-integration.md#L22-L26)及[决策](https://github.com/ryoumiyahayato/wwo/blob/08af0244/rust/strategic-host/src/formal_enterprise/production_methods.rs#L359-L390)。

如 493 提供正式关联，附 `retrofit_credit?: { contract_id, firm_id, target_pm, lender_id, principal, outstanding, annual_rate_bp, status, as_of_minute }`；必须核实合同用途、联到该厂和目标工艺，金额取正式已拨／未清本金。申请、批准未拨、已拨和已结清分开；无依据为 null，显示“未接入”，不声称“没有贷款”。查询基准时未找到公开的 493 拍卖／专项技改贷实现；后端合入后以其正式状态、利率、降档及清偿定义替换候选字段。此原型不规定新的贷款门槛。

## 四、接入时的验收对照

- 用同一游戏分钟投影发行人、挂牌与价格；切换页签/样例/重复打开不得触碰 Ledger、银行券、产线、存档或系统时钟。
- 无报价、未发行、超过 100% 覆盖率、War/Run 与已解除未复兑分别试验；覆盖率恰为 2500bp 时不因独立挤兑规则被停兑，恰为 4000bp 不是无条件复兑。
- 核验停兑原因来自后端而不是国名；英国 68.97% 来源可追溯，演示 AAA 永远不能被报告为真实报价。
- 原型切换市场不串标；同一案件多厂不重复分摊，报价过期或不满足竞价条件不能受理。低于挂牌、负数、空输入或小数不产生演示订单；模拟中标也不能改变真实所有权和债权。
- 缺 493 数据时不伪造默认债权、降价日程或贷款；正式接入时，四级**实付**合计不能超过已收、可分配的实际案款。
