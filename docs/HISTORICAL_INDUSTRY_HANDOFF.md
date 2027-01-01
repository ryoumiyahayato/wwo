# WWO 历史工业线交接 · 2027-01-01

**已按用户要求停工。** 从 V164 接续。未合入 `main`。下列路径相对 `D:\programs\WWO`。

## 目标和边界

重建 1900 年具名厂、设备、工料和真实市场。原装运营、制造、新建、扩产、改造、技术掌握及合法进口分别核权。缺制造知识不关停原装厂。不得按旧产量补厂或赠料、钱、技术、劳力。现金与信用差额均须为零。A 单独保留，B 不启用。

## 从哪里继续

`ryoumiyahayato/wwo` 共同基线 `1fb9b255`。原 `candidate/historical-industry-batch3-20261231` 的 `263a04fe` 及 V2 资料已保留。

| 用途 | 工作树 | 远端分支和恢复点 |
|---|---|---|
| 工业候选 | `wwo-industry-20261231` | `candidate/historical-industry-supply-20261231`，业务 `78fc7246a`，其后仅提交交接文档 |
| 隔离底稿 | `wwo-industry-20261231-next`，稀疏检出 | `candidate/historical-industry-supply-drafts-20270101`，`c9f062984`，基于 V164 |
| 科技线 | `wwo-tech-autonomy-20261231` | `dev/tech-autonomy-20261231`，按科技交接核最新提交 |

两棵工业工作树均已提交。先读两级 `AGENTS.md` 和[执行总纲](WWO_EXECUTION_MEMO.md)。本机默认仅跟踪 `main`，通过代理按全名查远端。不得直连 GitHub、强推、擅自合入主线、清理其他分支和工作树或覆盖正式程序与玩家存档。

## 最近实测边界

`f89e757bb` 两日档因逐票来源丢失被拒。修复后在 V152 入口复验一次，存档恢复通过，来源修订见 `8ab1ab4db`。`batch3_joint_v2_branobel_supply` 运行两个自然日，写档恢复后仅推进日期到 1913 年结算受控研究。开局、两次日结、受控段结束的现金与信用差额均为零。

| 项目 | 实际结果 |
|---|---|
| 机械 | 首日签购 6.111 组、到货 0.225。次日累计签购 11.864，在途 9.292、到货未装 2.572、安装 0。含旧存。货款、净运费、税为 41,497、7,883、552 生丁。回读一致 |
| 巴库 Branobel | 次日有料有工，柜存足、委托零，每批重置亏差 183.516 生丁。恢复后原经营者实付 200 生丁取得裂解技术，留安装费 39,000 后可购 69,640。需 5 组，本地不足 0.001 组，按千分组取整后外柜 1.595 组，可售 0.569，可运 0。85 处询源有 54 处缺煤、29 处无加煤市场、2 处无路线。未签购或投产 |
| 煤油 | 九区两日实购 24,803.619、6,637.765 吨，实燃 6,923.370、6,967.043 吨，有款未交均为零。全球产 26、0 吨。旧 `consumed` 混有其他地区购量，不能当全球实燃 |
| 巴黎 Clichy | 两日各发电并实售住宅 120 千瓦时，各付 17 生丁。另有 24、25 千瓦时未签。公灯和工业实用均为零。分清未接入、意向、签约和实用 |

本机 `wwo-industry-20261231-records` 内的 `v152-supply-01.log`、`v152-supply-02.log` 分别索引失败和成功的 `joint-d2.wwob`。查 `native slot=`。可恢复档在 `wwo-b3-joint-23276-1798785893302996800` 子目录。旧坏档保留勿改。

## 审计修复和未验证代码

源码相对 [src](../rust/strategic-host/src)。**V153–164 的新增功能、下表后四项和隔离底稿只做了源码检查，未编译运行。**

| 问题 | 修复和位置 |
|---|---|
| 改装来源 | `a711a570b`、`8ab1ab4db` 修复 `method_round` 暂时取走 `enterprises.lines` 后漏记制造者的问题。单票和联合证明共用 `formal_freight/retrofit.rs::machine_maker_at`，厂表临时为空时从 `funded_site_base` 取厂，核机厂和发货中心。未放宽读档。总量 10、具名 7、两票 6 和 4，逐票下限 3 和 1，联合 7，不可累加。实档东京两票 706、294 毫组回读下限 705、293 |
| 返航 | `a662953a8` 的 `formal_trade_arbitrage.rs::add_arbitrage_inbound` 不再用已确定返航货抵原目的地需求。正常在途、到站待售及货权保留 |
| 维修件 | 同提交 `bulk_trade/repair_parts.rs::requote_parts` 以交易端点、货站属地核禁令。主路和补煤改道共用准运方式 |
| 厂车预留 | `b61a512ce` 的 `formal_macro/machine_origin.rs` 按厂实扣，来源不明取每厂最少可证量。全柜仅扣一次 |
| 收购和扩产 | `78fc7246a` 核当前经营者、账户、收购付款及整套权限。收购当日不新签。缺安装权保留已付设备。`salin_rights.rs::signed_method` 统一推进与回读，核原票、厂、付款人、卖方和签日。V12 前普通收购厂保留原厂整套权限旧例，票上没有规则版本，完全同证的新旧票无法区分 |

V153–162 接实岗维修、备煤、巴黎余电与市役经费、坎皮纳井厂和重工业设备实购。V163 按到货时刻核补产。V164 对有仓、五层账户及正灯油篮或存油的零售点分记实购、家存、耗损和实燃，不扩贸易权。入口 `WorldBootstrap::load_joint_industry_v164_candidate`，候选选择值 `WWO_B3_INDUSTRY_VERSION=v164`。详见[工业史料与机制](HISTORICAL_INDUSTRY_SUPPLY.md)、[V2 记录](../audit/batch3/industrial-supply/evidence/joint-v2-d0-d1-080df819/README.md)。

## 两线合流

- 工业管 `formal_enterprise/production_methods.rs`、实产、通用货运和供电。科技管 `formal_personal_tech.rs`、`formal_freight/materials.rs`、验质与学习。可直接协调，不接管对方树。科技已套用 `wwo-industry-20261231-records\tech-pm-bridge` 两份补丁。
- 新签由 `verified_retrofit_operator` 核签约人，按 `required_technologies()` 查该经营者在该厂的权限。合流保留科技 `operator_pm_known_on`，原厂可用 `site_pm_known_on`。旧约保留原票核验，接科技 `contracted_pm_known_by(operator,plant,job,id)`，含 Salin。保留 `is_historical_operation_only()`。科技 `03e645115` 按收购时点分开实绩，`77b2558cc` 读剩余工时。合流时将 `staffed_technology_shift` 的乘法换成 `assigned_posts`，保留正数和上限校验。
- 科技厂车统一经 `seal_spares`。仅封存成功时调一次 `record_machine_hold(center,Some(maker),n)`，按千分组。
- 工业 `formal_freight/equipment.rs::dispatch_owned_equipment` 仍查原厂和扩产资格。合流保留科技 `4911ccfef` 的实际经营者和有效留款单校验，允许合法采购保管。保留工业实价、法域和运力校验。扩产意向与安装分别核资格。
- 底稿 `formal_freight/industrial_supply.rs` 及 `checkout.rs` 约定专料批号、实付、卸货和领耗。`FreightLot` 唯一记量，吨品按千克。`industrial_releases()` 为空，无可售批。未接科技领单及退货续运。`formal_macro/la_praz.rs` 未挂载，缺当班水量、实料、核薪派班和机耗。不得按铭牌发电。

## 接续优先级

1. 先对齐收购、旧约、采购与安装。`production_methods.rs` 的 `acquired_split_kit_occupies_only_buyers_slot`、`tractor_needs_both_cargoes_and_the_full_landed_budget`、`p492_split_machinery_debits_each_source_and_restores_one_order` 三个既有用例直接在 1900 年买后期设备，可能与新签资格冲突。未改未跑，不赠技术。
2. 追同厂同档实际设备来源、煤站、分批交付和首班工料。京都面粉厂已收 2.024 组，0.976 在途。不得延长模拟等货。
3. 巴库 `private_distribution.rs::bid` 缺工加薪仍按柜价。后续限当班已核井价，核一次节约、井薪、同柜已排工资和多批上限。V165 未实施。随后续建油储与进口、巴黎公灯和工业负荷、化工、生铁、钢及铁路设备。
4. 复用已有结果。6.3 Astra，子代理不用 persistent，仅用 low、medium、high。代码和冲突交责任人。主控错峰指定单人用 `rust/strategic-host/tools/wwo-cargo.ps1 -IsolatedLocal` 集中定向检查，先定目的、时限及停止条件。同一问题一次，实修后至多复验一次。不跑全量回归、七日及更长模拟，不以等事件为由续跑。周额度近 1% 暂停，不可读以用户通知为准。
