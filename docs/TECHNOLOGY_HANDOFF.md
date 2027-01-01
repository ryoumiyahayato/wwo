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
- `b667046d2` 按[实际投料和联产结果](../rust/strategic-host/src/formal_technology_exchange/practice.rs)判定实习与交流。只出煤油的原装批不能积累化工加工实习。班前掌握基础化工才可观察分馏。裂化另需分馏及 1913 年门槛。旧班据没有分批数，无法据此倒推联产，保留既有合法票据。
- `0e29c82d4` 按[在役批次、投入和班薪](../rust/strategic-host/src/formal_tech_routes.rs)估算改线前收益。设备须另购，厂内净余料只抵投料。缺报价或实货时不预记利润。
- `e0495b049` 核具名货款、承运票、发货日卖方知识和双方经营权。争议、退款或发货后才掌握不认作该次传授。现行设备采购向市场账户付款，缺少具名原厂关系。匿名购机不能授予企业间许可。
- `a96840925` 研发选题复用工业的永久禁改判定。南当旧矿仍可原装运行，不能以蒸汽排水改造申报研发用途。
- `dba9bfc59` 未验证工场续班只计逐班凭据。旧累计三班加一张新票可继续存读。已写成累计四班的混合档须有一至三张合法新票，且未达到实班掌握条件。无票满班不能据此恢复。已验证历史和格式不变。
- `7bc46037d`、`b334b605a` 在原[存档测试模块](../rust/strategic-host/src/formal_tech_native_tests.rs)中复用隔离的巴库 D1 原生档。读档后核实付、教育、在役工艺、改造与扩产资格。后续只推进科研日历，区分真实世界与受控日期。

第二批分支 `candidate/v164-tech-expansion-20270101` 从首组 `1aa41242e` 派生。首组联合运行不含这一批。`b05fcbc3b` 引入第一窗口的 [`372aa6450` 工业投资只读判定](../rust/strategic-host/src/formal_ai/industry.rs#L643)。`611aa7017` 将复制在役工艺所缺的技术及其前置纳入已有选题和付款前核对。只在有知识缺口时查询。D28 起按原资本评审日核实本厂实结、持续需求、利润、周转、经营权和自资购机能力。D56 起允许原自资限价预约的用途。无实货、未获贷的申请、仅有旧机运转记录，都不能当作设备到货。本次接口不下单。

### 学习与生产的边界

普通工艺实习累计五次带日期的有效观察。每厂每日最多选一项。基础间隔为研究天数除以四向上取整。小班无可核对的交流时额外延长间隔。工场的机床和蒸汽铁路课题按四个合格班，或许可后满三个合格班判定。设备样品不减班次。学校路径核实教师报酬及纸、煤票据。需要实岗的训练另查本雇主当班直薪。

| 渠道 | 取得条件及效果 |
|---|---|
| [本厂实习和交流](../rust/strategic-host/src/formal_technology_exchange/contacts.rs) | 转厂比较核前后两份实产、工钱和原经营者班前知识。两班相隔须小于七日。匿名现货只核到站数量、货运账、关税及本厂实购和投料，不能以货主名义授课。 |
| [工场许可](../rust/strategic-host/src/formal_technology_exchange/licenses.rs) | 核卖方掌握、挂牌与签约权，核买方实产、直薪、导师和可用资金。许可费按课题研究日数计生丁，由买方转给卖方。许可不能替代本地验收。 |
| [采用与扩产](../rust/strategic-host/src/formal_enterprise/production_methods.rs) | 有知识后仍须核厂址、经营者、现有工艺、设备款、到货和安装费。改造期间原线停产。实产另核岗位、原料、订单与当班结算。 |

### 联合前的自然世界对照

经济线 `d88384f87` 的法国普通人物 D7 原生档有 99 个在研组织，99 笔研究费共 9,907 生丁，未见本周新增结题。174 个组织有 183 条工艺实习记录，每条只有一次观察。其中四家只产煤油的厂曾误记化工加工。联合版须按同一经营者、工艺与实产复核。

同一经济候选 D7。柏崎炼厂有 17 批订单，每批重置毛利 412.43，缺煤 500 千分单位，未生产。巴库艾森施密特机器厂 D6 支付 75 研究计量标准，D7 没有有款需求，同时缺煤、铜、天然橡胶与钢，累计 0 批。圣彼得堡路德维希·诺贝尔厂累计 1 批，D7 有单，缺煤、铜和天然橡胶。这些研究和订单没有为巴库提供已交付设备。

厄瓜多尔榨油厂在主线 D2 第 2,880 分钟实付 100 生丁研究机床。经济候选无这笔付款。两份 D2 档的植物油有款需求均为 18.790290，库存均为 20.497850。经济候选将 20.497850 计入上游预留。按当日待交量清零推算，缺口由 0 变为 18.790290。[保供指令会冻结企业研究预算](../rust/strategic-host/src/formal_ai/research_autonomy.rs)。D3 派工才直接见到指令差异，未单独记录 D2 评审的退出原因。

### 首组候选实测

生产代码 `dba9bfc59`。Windows 隔离本地构建。D1 运行与日历续读用同一测试二进制。工作区同级 `wwo-v164-tech-20270101-records` 内保留原日志、首日存档和两窗接口，未提交存档或程序。

| 阶段 | 结果 |
|---|---|
| `01-technology.log` | 25 项通过。柏林首次建厂被建设方工艺授权拒绝，1 项失败。完整改造链未验证。 |
| `02-native.log` | 第二组筛选触发重复编译。停止本窗口重复编译，未执行测试。 |
| `03-native.log` | 复用第一组程序。原生读档及科研续算、教学时数、工种与电价比较 3 项通过。学校综合用例在 D1 尝试用开局专用接口增资，被账本拒绝，1 项失败。 |

D1 有 12 家企业和 1 个政府立项，共支付 1,330 生丁。奥吉尔维父子面粉企业及 10 家榨油厂、棉花种植场各付 100 研究机床。阿根廷政府付 140 研究交流配电。达尔林普尔农场从 `account:dalrymple_farm` 付 90 研究种子试验。D1 没有已付课程。后续仅推进科研结算和原机构排期，D91 种子试验结题，D113 农场另付 90 研究田间试验。D2 至 D113 不含市场、教学或生产结算。

| D1 组织与实产 | 当日权利和观察 |
|---|---|
| 新泽西标准石油贝永厂 2 批，仰光、布兰丹、柏崎炼厂各 1 批 | 都只产煤油，没有化工实习。四家中只有新泽西标准石油开局掌握分馏，具备技术上的扩产和重建资格。 |
| 巴斯夫 1 批，拜耳 1 批，萨兰德吉罗索尔维碱厂 20 批 | 巴斯夫开局掌握化工加工。拜耳和索尔维各取得一次化工观察，无重建和扩产资格。索尔维没有因使用索尔维法而掌握机床。 |
| 巴库诺贝尔兄弟 0 批 | 原装线每批重置毛利为 −215.938 生丁，账面可用 108,840。当地煤油当日有款需求 30.623 已满足。 |

巴库原生 D1 档恢复后，单独把日期移至 1913 年，按正式研究费支付 200 生丁。200 天后掌握裂化，现金 108,640。设备清单需机械 5,000 千分单位，另需安装费 39,000，停机 38 天。首期只报本地 2、外地 212，货价 779、运费 4,031、关税 23，共 4,833 生丁。未签采购合同，未支付设备款，未安装。裂化目标批将煤由 500 增到 880，另耗机械 12，煤油由 3,175 增到 6,100，并联产化工品 820，原油均为 10,000。以上批量按千分单位计。该配方未在该厂运行。

报价有 33 个供货点，含米兰 32、马德里 23、罗马 21。外地可供 4,361，加本地 2 后整单仍差 637。扣安装与周转预留后首期预算 69,523。按[首班实物核算](../rust/strategic-host/src/formal_enterprise/branobel/outlets.rs#L263)，原厂只预付了原油和煤，本地机械还差 10 才够一班。按[分期估算](../rust/strategic-host/src/formal_freight/retrofit/installments.rs#L59)，首期在途上取整 219 天，24 波外推 5,256 天，货运税费合计外推 112,921 生丁，超过可用预算和 1,095 天收益期。日志没有记录自主评估最先在哪一步退出。贝永厂在另一项受控研究中以原资金 217,560 支付 200 完成同一课题，未改动工艺及实物，巴库未同步掌握。

### 生产验证的计量口径

[柏林改造用例](../rust/strategic-host/src/formal_enterprise/production_methods.rs#L2903)的三个新建车间各用独立场景，出资方为 `organization:opening_berlin_merchant`。每间 36 平方米，按[作坊规模](../rust/strategic-host/src/tech_pm/mod.rs#L359)折算为整线百分之一批。研究、施工日期和市场条件受控。D2928 开始安装。表中为[工艺配方](../data/alpha/tech_pm_1900_1925.json)折算量，商品按千分单位，安装费按生丁，另付设备及运输款。

| 工艺和所需研究 | 设备 | 安装费 / 天数 | 每批投料变化 | 每批产品变化 |
|---|---|---|---|---|
| 平炉炼钢，炼铁与铸铁成分标准样品 | 机械 65 | 460 / 55 | 生铁 80 不变，焦炭 20 改煤 17，石灰石 10 降至 6 | 钢 74 增至 77 |
| 电力棉纺，发电与交流配电、机床与车间调湿 | 机械 43、钢 7、铜 2 | 285 / 32 | 原棉 50 不变，煤 10 改为电力服务 21、机械 1 | 棉布 42 增至 44 |
| 电力造纸，发电与交流配电、机床与车间调湿 | 机械 40、钢 6、铜 1 | 275 / 35 | 纸浆 50、化工品 2 不变，煤 5 改为电力服务 16、机械 1 | 纸 44 增至 47 |

旧配方列是同规模对照，不能视为改造前实际出货。钢厂先消耗设备包所带首班燃料，再检查缺煤停产。实结批次、工种配置和师资凭证分别核对。[通用排班](../rust/strategic-host/src/formal_enterprise/settlement.rs#L883)允许适龄劳力填岗，毕业资格能拓展熟练岗来源。工程岗计入熟练岗。工种名额、工程工资和持证人数不能互推。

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
