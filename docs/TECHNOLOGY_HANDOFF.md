# WWO 科技线交接 · 2027-01-01

## V164 第二窗口

从已验收主线 `ffbab151e` 和两窗共用售货凭证修订 `237bfc7fb` 开工。分支 `candidate/v164-tech-20270101`。旧批次的开局库存、测试授予及未接入草稿不计入本轮。

| 责任 | 唯一写入者与调用次序 |
|---|---|
| 研发 | 第二窗口。[自主排期](../rust/strategic-host/src/formal_ai/research_autonomy.rs)调用[研究账](../rust/strategic-host/src/formal_tech.rs)。企业从可用额扣欠薪及经营预留后至多使用余量的一半。政府以可支配额的一半为限。常规课题每个研究日 1 生丁，立项一次支付。需试制的项目另核试制费用。 |
| 工场与交流 | 第二窗口。[工场合同](../rust/strategic-host/src/formal_tech_workshop_wait.rs)在排队前确定返岗资格。[班次验收](../rust/strategic-host/src/formal_technology_exchange.rs)后才结清原单。直薪、售货、设备到货、许可证各按原凭据认领。 |
| 实物与结算 | 第一窗口。保留 `formal_step.rs`、`formal_macro.rs`、`formal_enterprise/`、`formal_freight/`、账本及前台。当天先按在役工艺结算，后做科技验收和改造评估。科技方不发单、不补货、不代扣工业款。 |
| 使用资格 | 原装设备可在原权属条件下运行。扩产和改造另核经营权、日期和技术。已签合同按签约时的主体和凭据回读。收购不传授知识。 |

### 候选改动

- `828189cf4` 修复等待中的自主工场课题漏认最后一班。原单必须仍有资格、无其他课题占用并实际验收。不能靠经过日数或读档时去除实岗要求结题。
- `b667046d2` 按[实际投料和联产结果](../rust/strategic-host/src/formal_technology_exchange/practice.rs)判定实习与交流。只出煤油的原装批可学分馏，裂化仍受年代和前置约束。扩建班实际产出化工品后才有化工加工实习。旧班据没有分批数。缺少逐日记录时不以后来的扩产倒推原班联产，既有旧档不按猜测清账。
- `0e29c82d4` 按[在役批次、投入和班薪](../rust/strategic-host/src/formal_tech_routes.rs)估算改线前收益。设备须另购，厂内净余料只抵投料。缺报价或实货时不预记利润。
- `e0495b049` 核具名货款、承运票、发货日卖方知识和双方经营权。争议、退款或发货后才掌握不认作该次传授。现行设备采购向市场账户付款，缺少具名原厂关系。匿名购机不能授予企业间许可。
- `7bc46037d` 在原[存档测试模块](../rust/strategic-host/src/formal_tech_native_tests.rs)中复用隔离的巴库 D1 原生档。读档后核实付、教育和炼厂观察。后续只推进科研日历，区分真实世界与受控日期。

### 学习与生产的边界

普通工艺实习累计五次带日期的有效观察。基础间隔为研究天数除以四向上取整。小班无可核对的交流时额外延长间隔。工场的机床和蒸汽铁路课题另按四个合格班判定，若有付费许可则须在许可后完成三个合格班。设备样品不减班次。学校路径核实支付给教师及纸、煤的票据。需要实岗的训练另查本雇主当班直薪。

---

## 旧批次交接原文

按用户要求停工，等待新对话接管。仓库 [ryoumiyahayato/wwo](https://github.com/ryoumiyahayato/wwo)，共同基线 `1fb9b255`，原交接分支 `candidate/technology-batch3-20261231` 的 `56f5c44e`。未合主线，未合工业线。

| 用途 | 位置与恢复点 |
|---|---|
| 科技候选 | `D:\programs\WWO\wwo-tech-autonomy-20261231`，`dev/tech-autonomy-20261231`。最后代码 `738568518`，其后仅本交接文档。用 `git log -1` 取文档提交，`git log -1 -- rust/strategic-host/src` 取代码提交。无未提交源码。 |
| 五份未接通原件 | `candidate/tech-autonomy-drafts-20270101` 的 `a899feb81`，从 `77b2558cc` 分出。用 `git diff 77b2558cc a899feb81 --stat` 查文件，勿整支合入。 |
| 工业对端 | `candidate/historical-industry-supply-20261231`，业务 `78fc7246a`，[交接 533d13346](https://github.com/ryoumiyahayato/wwo/blob/533d133469b7690358019b3ca2123bfe96c1db54/docs/HISTORICAL_INDUSTRY_HANDOFF.md)。工业专料与自备电草稿 `c9f062984`。 |

## 目标与已接机制

目标是让政府、企业和其他组织自主选题、投入、调整和续研，包括玩家直管组织。明确命令、暂停、权限、章程、资金和人员约束优先。按组织区分发现、学习、掌握、采用和实效。收购不转授技术。不开个人树，不增普通人。

试验、试制和演习须落实人手、经费、设施和材料，不要求已有最终场景或实际参战。掌握后可待料、待设备、待许可。缺用途或成本依据不收费。复用正式账本、库存、人力、运输与货权。必要共用接口可自补，新产业、大批通用商品、底图及世界规则变更须集中请示。

源码相对 [rust/strategic-host/src](../rust/strategic-host/src/)。下列为代码范围。

- `formal_tech.rs`、`formal_tech/preliminary.rs`、`formal_tech_institutes.rs`、`formal_personal_tech.rs` 管计划、试验、合作、指令及停研。`formal_technology_exchange/` 按实际产班、转厂人员、货物交付、许可访问、地方调查和组织接触累计学习。
- `tech_pm/`、`formal_finance/roads.rs`、`formal_freight/trains/`、`formal_technology_v2/` 接实付改线、炼油、政府路桥验收、铁路、航空和复建。地理廊道只供选址。
- 军事有装备、训练、实航、模拟海况、雷达侦察和同站康复。见 `formal_navy/track.rs`、`formal_army/care/`。社会有社团议事、刊映录放和统计机班。见 `formal_tech_social.rs`、`formal_telegraph/disc_room.rs`、`formal_technology_v2/statistics/`。

## 本轮审计处理

| 恢复点 | 规则及合流条件 |
|---|---|
| `4911ccfef` 收购 | 工业原作者提供两份补丁。新签和军械预览核对厂址、实际经营者、技术资格及付款账户。原厂有、买方无时拒签。原厂无、买方有时按买方资格和厂址条件判断。清算仅记日期，新签从结案次日起。旧单限原款、目标、前序工艺、收购凭证和迁移截止，不能用于新签。见 `formal_technology_v2/retrofit.rs`，`formal_save_native.rs` 恢复时先读存档的原信贷账。 |
| `4911ccfef` 进口 | 有效留款单可按原限额、交易法域和路线进口。到货无许可保留 `Delivered`，后续再判安装。新扩产、放贷、即装与开工分别核 `can_expand_industrial_line`、`can_commission_method`。保留科技 `dispatch_owned_equipment` 的经营者、货主与账户检查，采购层不以扩产资格否决合法货权。 |
| `9b1084ba5` 铁路 | `formal_freight/trains/learning.rs` 用 `rail_sample` 和 `rail_settled` 统一现场、售货、到站待结和历史课票核验。限鲜冷链票不得经恢复取得资格。 |
| `559d6de7f`、`d3da1ef2c` 预留 | 厂车和机件按具名厂统一到 `formal_macro/local/spares.rs::seal_spares`。工业 `b61a512ce` 有来源账。两线尚未合并，科技树从当班产出中预留并传厂号，尚未登记工业来源。合流时在该处实际预留后仅调一次 `self.record_machine_hold(center, Some(_maker), n)`，n 为机械千分组，勿换算、重复扣量或在收退时再调。返航由工业 `a662953a8` 主修，`InTransit` 预约已有返航时刻即退出原目的地覆盖，保留到站待售。 |
| `77b2558cc` 工时 | 学校、科研先锁实岗，工业实扣后转交余额。撤销预留按原量返还。录放、电话与运输结算后，统计实付再扣。驻站按余岗、中心和辖区余时结算，已入 `worked_hours` 不重扣。居民结算回传辖区余额，非采掘区共用 `civil_budget`。见 `formal_enterprise/settlement.rs`、`formal_technology_v2/statistics/work.rs`、`formal_macro/local.rs`、`formal_army/care.rs`。 |

## 覆盖与验证边界

| 口径 | 当前可确认值 |
|---|---|
| 资料 | [研究资料](../data/technology_foundation/research.json) 300 项，原有 109、新增 191。另有[社会资料](../data/technology_foundation/society.json) 35 条，含 16 个主题和 19 种实践。 |
| 研究接入 | 原有 109 项沿用旧路径。新增 191 项中静态登记 173 项，军事 70、生产 36、社会 67。合计 282 项有入口或登记，不能据此算完成率。可付费数随实用条件、材料和主体而定。 |
| 实际掌握 | 全局数未测。[1900 年开局](../data/world_map/historical/tech_tree_1900.json) 有 55 个政府、673 条、47 个不同课题，只作开局依据。 |
| 实际采用 | 当前全局数未测。`03e645115` 为有权限的本组织按分类去重，区分已签待实施和已采用。 |
| 实际生效 | 当前全局数未测。实绩须有实际业务量。收购后另核实际班次和买方工资。签约、采用与实绩有交集，不可相加。 |
| 已验证 | `738568518` 经隔离 `check --offline --bin wwo-map-lab` 复验通过，库 2 条、程序 4 条警告。修复驻站与邮政重名、两处队列类型和欠薪扣减。本版逐题验证数未统计，本轮审计修复未做运行或存读档复验。 |

旧证据见 [第三批审计](audit/batch3_technology_20261231/README.md) 及 [V2 补正](audit/batch3_technology_20261231/V2-technology-rerun/README.md)。旧版通过 8 个场景，补正后另过 2 个。可确认完成研究的包括普查制表、度量衡和炼油裂化。旧版炼油用例有开局机器虚增，不能证明当前真实采用。既有 `f1ecdd53f` 的 `tech_survey_bounded_comparison_respects_missing_stock` 通过。军用实装用例 `tech_service_paid_trials_apply_to_issued_shares_in_field_round` 卡在 P73 开局映射区 4438 后终止，未出结论。未追加世界模拟。

## 合流边界和下阶段优先级

1. **先对齐两线。** 科技管 `formal_personal_tech.rs`，工业管 `formal_enterprise/production_methods.rs`。保留工业 `salin_rights.rs::signed_method` 原票及前后工艺校验，调用 `contracted_pm_known_by(operator, plant, job, id)` 核签日权。旧约资格主体可能与付款人不同。工业 V12 前同证旧票缺版本，合流须核迁移截止。新签走 `verified_retrofit_operator(..., None)`，只留一套实现。`formal_freight.rs`、`formal_step.rs`、`formal_save_native.rs`、`formal_enterprise/settlement.rs` 逐段保留双方逻辑。`staffed_technology_shift` 适配工业 `plant.assigned_posts(batches, plant.workers_per_batch)`。下次集中验证优先两种收购方向、原约、到货待装、冷链回读及同班抢占。
2. **接真实供给。** 工业管产批、市场、厂内电、实付、派运和库存。工业底稿 `formal_freight/industrial_supply.rs` 约定 `industrial_offers → quote_industrial_supply → buy_industrial_supply → industrial_receipt → consume_industrial_supply`。科技下单、实卸验质、试制及领耗。厂号、品号、分钟、序号定位批次，货票、买方、领用单去重。吨品 `quantity_milli` 即 kg。品号 `alumina`、`cryolite`、`aluminium_electrodes`、`low_carbon_ferrochrome`、`primary_aluminium`。La Praz 电解及电力归工业，板材与机身归科技。当前无可售批。不得用史料额度或报价电量代实物。科技底稿 `formal_freight/materials.rs`、`formal_freight/materials/orders.rs` 与 `formal_macro/short_legs/materials.rs` 不启用。
3. **补实效与自然传播。** 关注旧步枪、速射炮按实装份额生效，无人续研、实际接触和社会活动。草稿 `formal_army/care/carriage.rs` 和 `transport/operations/recovery.rs` 仅有状态、报价与双程预约。拟由接收医院派车并实付空驶，伤员离队、在途、入院、返队与受阻重订未接。
4. **新增余 18 项。** 军事为航空补给、野战血库、感染治疗、远程轰炸机、全金属战斗机、喷气战斗机、直升机后送、远程护航、喷气机轮换。生产为轻合金板、实验反应堆、晶体管、制药量产、燃气轮机、金属机身、远程客机、涡喷。社会为电视广播。登记见 `formal_tech_foundation.rs`、`formal_tech_social.rs`、`tech_pm/expansion.rs`。35 条社会资料仍有未落地行为。

## 工作约束

读工作区及仓库 `AGENTS.md`，核工作树与远端。GitHub 须走代理，本次 `127.0.0.1:7890`，失败先查代理。两线可直接协调，不接管对方树。主控调度、复核和集成，责任执行者改代码和解冲突。6.3 Astra，子代理非 persistent，限 low、medium、high。

默认静读，复用已有结果。编测先错峰，指定一人用 `rust/strategic-host/tools/wwo-cargo.ps1 -IsolatedLocal`。本次 `WWO_DATA_DIR` 指向 `D:\programs\WWO\wwo-main-acceptance-20261231-records\data`。同一问题一次定向检查，修后最多复验一次。禁长跑、全仓回归、额外门禁和指纹清单。额度近 1% 或收到停工指令即停。不得混入 A/B、恢复地图和旧组织任务、合主线、强推、清理他支或覆盖正式程序及玩家存档。
