# 生产技术逐项接入

[研究资料](../../data/technology_foundation/research.json)按方向的 `domain = production` 取 105 项。原 61 项的名称、年份、前置取自[原目录](../../data/world_map/historical/tech_tree_1900.json)。增 44 项中，36 项进付费目录，8 项仅有资料。原目录另有 9 项未找到正式选题用途。下表记代码能做的事，不统计全世界已采用或已生效的数量。

[第六组记录](../TECHNOLOGY_HANDOFF.md#L86)到 D35 没有新结题、新掌握、许可、签改造或安装。大西部铁路工场有一次空气制动观察，20 家商户共 26 次计量观察。另一次[首日档定向推进](../TECHNOLOGY_HANDOFF.md#L449)只结算研究，到 D113 有 12 家结题、17 项新签资格，未产生新安装。两组不能拼成一次生产实绩。

## 读表

源码相对 [strategic-host/src](../../rust/strategic-host/src/)。年份为最早研究年。斜线后是该组织须先掌握的全部直接前置。未列即无。下游用途须已到年，且本组织仍缺该项。只列主要用途。付费候选仍要核运营者、名额、资金、暂停、欠薪及拨款。政府议程只能排已有候选。详见[研究排序](research.md)。

- **线**指可换的同配方生产线、确有扩线用途的在役线或商户已评估的新厂。须满足厂址、年份、前一工艺及专门用途。**前**指由下游缺项倒推。**无用途**指已在原目录，没找到可发起的正式路径。**未登**指未进入付费目录。见 `formal_tech_foundation.rs::Foundation::activate`，`formal_tech.rs::government_routes / ranked_effects / missing_research / can_study / pay_selected_study`。**预研**限已付实班、适用工艺、另购并耗尽试料，不能抵安装或实产。见 `formal_tech/preliminary.rs::prior_route / production_trial_quote`。
- **研**为付费结题。**合**为政府与有实习关系的企业共同出资、完成有效工作日后双方取得。**班**为本厂相关实产、派工至少两人、当班凭据无争议、先修与年份满足、未付费在研，分隔五次观察后掌握。**工**为对应机械或铁路工场实习。需钢料、实产、实岗、无欠薪及人口池剩余师资。通常四次验收，许可生效后可凭三次受许可验收。签有实习要求的研究不能只靠日历。见 `formal_tech.rs::settle_research_day / technology_known_by`、`formal_tech_institutes.rs::shared_topic / close_partnerships`、`formal_technology_v2.rs::dated_holder_learning`、`formal_technology_exchange/practice.rs::subjects / observe_industrial_practice`、`formal_technology_exchange.rs::workshop_queue / earned_at`。
- 传播栏的**转岗**限已有人员在两厂可核的相隔不足七天的实付班次、原厂事先掌握、同配方且两边都能学该题。**跨料**指转岗时原厂产物正是新厂用料，双方工艺也须匹配。**市样**指本地可比的完税现货。**调机**指已投用设备的指定操作。这些条件仅能优先安排本厂观察、免小班额外间隔。市样与调机不证明卖方传授。**许可**限两类工场，须挂牌、有效接触、签约与实付，再验收。**—**表示未查到可核的跨组织传授或专门比较路径。专门订单注明实际作用。
- 见 `formal_technology_v2.rs::collect_technology_v2_evidence`、`formal_technology_exchange/contacts.rs::employees / compare / compare_operation / comparison_subject / commissioning`、`formal_technology_exchange.rs::review_delivered_licenses`。具名样机接收还要求实运、付运费、完税、同业和发货前已知。`formal_bootstrap/bulk_trade/transfer.rs::dispatch_reference` 受 `cfg(test)` 限制。不能从收货代码推定自然发运。改造设备的 `formal_freight/equipment.rs::dispatch_owned_equipment` 单独记账。
- 表内工艺名取自[基础配方](../../data/alpha/tech_pm_1900_1925.json)、[工业补充](../../data/tech_v2/industrial_methods_1900.json)和 `tech_pm/expansion.rs::append`。须满足整张配方的知识和设备要求，另付改装款、停工、到货、安装。只有日结实批消耗投入、占用工时并产出。数值按目录单批千分单位，实际另折算规模。见 `tech_pm/mod.rs::required_technologies`、`formal_enterprise/production_methods.rs::commission_status / conversion_decision / settle_production_methods` 和 `formal_enterprise/settlement.rs`。原装线可继续运行。开局名单、样品、旧运力回读和 `technology_expansion_candidate` 不计新应用。

## 原有 61 项

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `ironworks` | 近代高炉炼铁 | 原 | 1900，线·高炉、钢厂 | 研、班·炉钢 | 转岗、跨料·生铁 | 高炉耗铁矿、焦炭、石灰石产铁。与机床可换转炉 | 高炉实产吨数另作试制经验，不直接结题 |
| `turbine_generation` | 汽轮发电机组 | 原 | 1900/发电机、机床，线·电厂 | 研、班·火电 | 转岗、调机 | 换汽轮机后煤耗 5000→4200，实发电力服务 | 仍需煤与班次 |
| `metric_standards` | 公制长度基准传递 | 原 | 1900，涉钢等商户、用钢厂或量规线 | 研、合、班·机钢纺等、跨市成交五次 | 转岗、跨料·钢、铜、铜矿及机件、市样·钢铜、调机、合研 | 兵工量规装配，机械厂配磨轮精加工 | 商户比对见 `formal_freight/measurement.rs::observe_merchant_measurement` |
| `abrasive_wheels` | 碳化硅磨料加工 | 原 | 1900/发电机，线·磨轮精加工或野炮订造 | 研、合、班·机械兵工 | 转岗、跨料·机件、调机、合研 | 机床、公制和磨轮共开精加工线 | 野炮另核战事和订造 |
| `synthetic_graphite` | 电炉人造石墨 | 原 | 1900/磨料，线·电弧炉 | 研 | — | 钢厂另有炼铁、交流配电并换炉，耗电炼钢 | 未分立石墨库存 |
| `electrolytic_aluminium` | 电解炼铝 | 原 | 1900/发电机，无用途 | 未见新掌握 | — | 无正式电解批 | 氧化铝、冰晶石、电极与原铝实货未接。试制受封料限制 |
| `gauge_blocks` | 组合量块校准 | 原 | 1901/公制、磨料，线·装配或前·质控 | 研、合、班·机械兵工 | 转岗、跨料·机件、调机、合研 | 配移动装配线，机械厂按新班组装配 | 另需设备 |
| `process_air_control` | 车间空气调湿 | 原 | 1902/机床，线·电驱纸厂、棉纺 | 研、班·化工纸纺等 | 转岗、跨料·化工料、调机 | 交流配电和调湿设备到位，改连续抄纸或调湿棉纺 | 桥接另验机床 |
| `thermionic_diode` | 热电子整流管 | 原 | 1904/发电机，前·三极管、无线电试验 | 研 | — | 开放信号放大研究，军用无线电台架核整流知识 | `formal_army/motor/radio.rs` 的 Bench，无器件库存 |
| `froth_flotation` | 泡沫浮选选矿 | 原 | 1905/基础化工，线·铜矿 | 研、班·铜铁矿 | 转岗 | 铜矿接交流电并装浮选设备，改矿料、电力与工时 | 铁矿观察不授权铜矿换线 |
| `foundry_reference_samples` | 铸铁成分标准样品 | 原 | 1906/炼铁，线·钢厂平炉 | 研、班·高炉钢厂铜冶炼 | 转岗、跨料·生铁、市样·生铁 | 炼铁与样品校验齐备可装蓄热式平炉，改用平炉炉料 | 不自动剔除所有次品 |
| `phenolic_moulding` | 酚醛树脂模塑 | 原 | 1907/基础化工，无用途 | 未见新掌握 | — | 无正式模塑生产线 | 缺树脂、绝缘件和重复模具订单 |
| `self_aligning_bearings` | 调心球轴承 | 原 | 1907/量块，线·电驱毛纺或前·精磨 | 研、班·机械棉毛纺 | 转岗、调机 | 毛纺配交流电和精梳设备，每批岗位 850→580 | 轴承供货另走精磨订单 |
| `electrostatic_collection` | 工业烟尘静电捕集 | 原 | 1907/汽轮发电，线·水泥窑 | 研、班·水泥 | 转岗 | 交流供电和捕集设备到位，石灰石 10000→9600 | 水泥仍为 8000 |
| `moving_assembly` | 移动装配线 | 原 | 1913/机床，线·机械装配或抽检 | 研、班·电驱机械 | 转岗 | 配量块用装配线，配质控用抽检线 | 各有工时和设备账 |
| `stainless_steel` | 耐蚀铬钢冶炼 | 原 | 1913/铸铁样品，无用途 | 未见新掌握 | — | 无正式耐蚀钢批或换材减损 | 低碳铬铁未接。普通合金钢件不替代 |
| `refinery_cracking` | 炼油厂热裂化 | 原 | 1913/分馏，线·炼油厂 | 研、班·原油制动力油 | 转岗 | 分馏基础上装裂化线，改变原油成品组合和煤耗 | 旧定向用例只支持结题 |
| `crystal_analysis` | X射线晶体结构分析 | 原 | 1915/基础化工，线·钢样检验 | 研 | — | 钢厂有炼铁及检验台，按合格钢量入库，另记剔除 | 连轧沿用检验基础 |
| `centrifugal_chillers` | 离心式集中制冷 | 原 | 1922/调湿，线·乳业或前·港冷库、速冻 | 研 | — | 乳脂检验、制冷设备、用电齐备，奶损 720→120 | 港口及肉品另办 |
| `statistical_process_control` | 生产质量控制图 | 原 | 1924/量块，线·机械抽检或备件实单 | 研、合 | 合研 | 配移动装配线，机械抽检返工，钢耗 3300→3250，电耗 1300→1150 | 抽样验收另研 |
| `field_trials` | 农事试验站与田间对照 | 原 | 1900，线·谷棉田或前·育种施肥 | 研、班·麦玉米棉田 | 转岗 | 传统麦作、玉米和棉田新签核此项。也是公田试验前置 | 不给普通耕种加产 |
| `mendelian_breeding` | 孟德尔作物杂交育种 | 原 | 1900/田间对照，线·春麦或政府成对试田 | 研、班·玉米 | 转岗 | 配早麦开春麦线。政府可送种试种 | 种源与播种付费另核 |
| `qanat_irrigation` | 坎儿井自流灌溉 | 原 | 1900，前·政府低地排涝 | 研 | — | 排涝研究检查先修 | 无独立自流渠道供水结算 |
| `soil_survey` | 农业土壤调查制图 | 原 | 1900/田间对照，线·麦田分区或前·排涝 | 研、班·麦棉 | 转岗 | 配推广网络，麦田按分区配方投入磷氮肥 | 公田地力还看实际地块 |
| `seed_testing` | 种子纯度与发芽检验 | 原 | 1900，线·麦种净选或玉米制种 | 研、班·麦玉米棉田 | 转岗 | 净选线耗种麦和机械，另记损耗。也供育种 | 不发免费良种 |
| `cream_separator` | 乳品离心分离 | 原 | 1900，线·牧场分乳 | 研、班·产奶 | 转岗 | 配乳脂检验、电力和分离机，出奶 5500、黄油 240 | 同批不再记常温线产出 |
| `butterfat_testing` | 收奶乳脂定量检验 | 原 | 1900，线·集乳、分乳或冷链 | 研、班·产奶 | 转岗 | 牧场相关线新签核验，分乳和制冷各需另一技术 | 未见按乳脂实测值分级定价 |
| `early_wheat` | 短生育期春小麦选育 | 原 | 1906/杂交育种、种检，线·春麦 | 研、班·麦田 | 转岗 | 配育种、种麦和磷肥，春麦线出麦 21600，损耗 280 | 不据名称推算缩短季节 |
| `meat_inspection` | 屠宰与肉品卫生检验 | 原 | 1906，线·肉用牧场 | 研、班·肉畜、制肉、罐藏 | 转岗、跨料·肉、市样·肉 | 肉用牧场按玉米、盐投入，产肉和皮 | 未见独立病肉批检疫 |
| `synthetic_nitrogen` | 合成氨氮肥工业 | 原 | 1913/田间对照、高压催化，线·哈伯、拖拉机麦田 | 研 | — | 高压化工线耗煤、电、机械和空气水，产通用化工品 4000。麦田另有改线 | 同商品号不能证明特定氮肥交付 |
| `farm_extension` | 农业试验与推广网络 | 原 | 1914/田间对照，线·推广站测土或前·区域试验 | 研 | — | 麦场须同时有土壤调查，分区线用磷肥 480、硝酸盐 220 | 未见向全体农场授知 |
| `grain_grading` | 商品谷物统一分级 | 原 | 1916/种检，线·商品麦分级或前·烘干 | 研、班·麦田制粉 | 转岗、跨料·麦、市样·麦 | 分级线耗电、机械和种麦，出麦 20700，损耗 690 | 非多等级独立库存 |
| `farm_tractors` | 批量制造农用拖拉机 | 原 | 1917/移动装配、内燃、机械收割，线·机械麦作 | 研 | — | 合成氮肥及设备齐备，耗动力油、机械与化工品耕麦 | 未见独立拖拉机商品批 |
| `double_cross_maize` | 玉米双交制种 | 原 | 1918/杂交育种、种检，线·双交玉米 | 研、班·玉米 | 转岗 | 种检、玉米种与磷肥到位，双交线出玉米 21500，损耗 420 | 仅该工艺 |
| `row_crop_tractors` | 中耕作物通用拖拉机 | 原 | 1924/农用拖拉机，线·玉米或政府有沟试田 | 研 | — | 配内燃机按油料和机械播种中耕。公田另可刮沟施肥 | 公田还需排涝、测肥及机手 |
| `experimental_plot_statistics` | 田间试验方差分析 | 原 | 1925/田间对照、土壤调查，线·精准施肥或前·养分诊断 | 研 | — | 配拖拉机和合成氮肥，麦产 21000，化工品 550→400 | 不改变其他麦线 |
| `steam_railway` | 蒸汽铁路运营 | 原 | 1900，商户铁路交售或前·重载等 | 研、工·铁路、商运五票或修复交运五单 | 铁路工场许可、转岗引介，商户他营列车交售 | 购机车给水棚，备煤水和班次，按货票出运返库 | `trains/learning.rs::rail_settled` 排除冷链、退款、自有机车学习 |
| `electric_tramway` | 城市有轨电车 | 原 | 1900/发电机，无用途 | 部分开局，未见新掌握 | — | 仅接未启用的交流干线前置 | 缺电车开行、通勤与岗位可达结算 |
| `electric_metro` | 电力地下铁路 | 原 | 1900/蒸汽铁路、发电机，无用途 | 部分开局，未见新掌握 | — | 无地铁线路运营消费 | 缺地下线、车辆和实载通勤 |
| `rail_air_brakes` | 列车自动空气制动 | 原 | 1900/蒸汽铁路，前·政府重载 | 研、班·铁路工场 | 转岗 | 重载研究检查先修 | 无独立制动改装减时 |
| `refrigerated_shipping` | 冷藏船舱运输 | 原 | 1900，前·港商冷藏中转 | 研 | — | 冷藏中转研究检查先修 | `quay_cooling.rs` 仅管候船，舱位可用不证明航段应用 |
| `coastal_lights` | 沿岸透镜灯塔 | 原 | 1900，无用途 | 部分开局，未见新掌握 | — | 无独立夜航引导消费 | 缺灯塔覆盖和实航判定 |
| `powered_flight` | 可控动力飞行 | 原 | 1903/内燃，政府场站完成 Exam 或前·航空 | 研 | — | 经费、飞机、燃料、机组、天气齐备后试飞，后续可飞邮等。直管政府沿用 28 日评审，受权限、手令、撤单和供方许可约束 | `aviation/orders.rs::flight_topic / air_authorized`、`flights.rs::sortie` |
| `ac_mainline` | 交流干线铁路电气化 | 原 | 1907/蒸汽铁路、电车、交流配电，无用途 | 未见新掌握 | — | 无正式电牵引换装 | 缺区段供电、机车电耗和牵引结算 |
| `marine_gyrocompass` | 船用陀螺罗盘 | 原 | 1908/量块，前·驱逐舰、快速战列舰等 | 研 | — | 军舰研究检查先修 | 未见民船低能见度绕航耗油变化 |
| `ocean_diesel` | 远洋柴油机货轮 | 原 | 1912/压燃，无用途 | 未见新掌握 | — | 现有燃油锅炉改装仍用分馏知识 | 无对应柴油货轮船型与结算 |
| `electric_canal_locks` | 大型运河电动船闸 | 原 | 1913/汽轮发电，无用途 | 未见新掌握 | — | 无通闸排队消费 | 缺闸址、供电与过闸占用 |
| `flying_boat_service` | 水上飞机定期客运 | 原 | 1914/动力飞行，政府有旅客申请、有效码头、已飞记录与报价 | 研 | — | 船体或机件转运装配、试飞、售票，按班载客 | `water/work.rs::water_study` 依赖 `passenger.rs::book_boat` 的玩家申请，未见自治客源 |
| `interregional_highways` | 跨区干线公路衔接 | 原 | 1921/道路清查，政府土路完工开放且有邻路 | 研、共站异区道路五班比对 | — | 支付工料，建成二级衔接段，更新该路，开放铺装 | `roads/records.rs::road_study_site` |
| `machine_tools` | 机床与互换零件 | 原 | 1900，政府常设或线·机械、蒸汽轧棉、液压榨油、辊磨等 | 研、工·机械、班·铁路兵工 | 机械工场许可、转岗引介，铁路兵工转岗比对 | 机械厂耗钢铜煤胶制机械。棉场装轧棉机，普工 50→33，添煤 40 | 机器另购，不能替代其他技术 |
| `electric_generators` | 发电机与城市供电 | 原 | 1900，线·火电或前·政府交流配电 | 研、班·火电 | 转岗 | 往复式机组煤 5000、水泥 50，发电服务 6000 | 电力须实发 |
| `ac_distribution` | 交流输配电 | 原 | 1900/发电机，政府常设或线·矿井、钢厂、纺织 | 研、班·火电 | 转岗 | 配机床可电力提升，配石墨和炼铁可电弧炼钢 | 跨区调电另研另建 |
| `chemical_processing` | 基础化工与染料工艺 | 原 | 1900，线·制碱、皂玻、焦炉回收等 | 研、班·化工、皂玻、回收焦炉等 | 转岗、跨料·化工料 | 按制碱、制皂、玻璃或副产回收配方实耗实出 | 普通焦炉无回收观察 |
| `petroleum_distillation` | 石油分馏炼制 | 原 | 1900/基础化工，线·分馏、采油、海船锅炉 | 研、班·炼油 | 转岗、市样·原油 | 炼厂分馏出动力油和适用副产。原蒸汽船合格才可改油炉 | 阿萨姆原装批另核副产 |
| `internal_combustion` | 四冲程内燃机 | 原 | 1900/机床，线·玉米机械化或政府有适用航空机厂 | 研 | — | 配中耕拖拉机，耗动力油、机械，改播种班次 | 航空另核 `engine_field_need` |
| `compression_ignition` | 实用压燃柴油机 | 原 | 1900/内燃，线·内燃发电或前·柴电机车 | 研 | — | 配发电机，原油 1800、机械 20，发电服务 5500 | 未解锁柴油货船 |
| `thermionic_triode` | 三极管信号放大 | 原 | 1906/整流管，前·长途电话、电子计算机等 | 研 | — | 中继、广播、雷达等核放大知识，另需设备、工时 | `formal_telegraph/telephone.rs`、`broadcast.rs` |
| `high_pressure_catalysis` | 工业高压催化设备 | 原 | 1913/基础化工、机床，线·哈伯或前·炼油橡胶 | 研 | — | 合成氮肥与高压知识合用，改装哈伯线 | 仅结题无化工品 |
| `mechanical_reaping` | 畜力收割与脱粒机械 | 原 | 1900，线·麦场收割或前·拖拉机 | 研、班·麦田 | 转岗、调机 | 配过磷酸钙，耗磷肥原料和种麦，产麦 21700 | 无单列燃油投入 |
| `superphosphate` | 过磷酸钙施肥 | 原 | 1900/田间对照，线·磷肥联产或麦场收割 | 研、班·磷硫化工 | 转岗 | 化工厂配基础化工，酸化出通用化工品。麦场收割线用磷肥原料 | 两端品号不同，不能推为同批流转 |
| `rail_block_signalling` | 铁路闭塞与联锁 | 原 | 1900/蒸汽铁路、民用电报，前·集中行车控制 | 研 | — | 集中控制研究检查先修 | 未见单独信号间隔加成 |

## 新增 44 项

**公田**限财政辖区、无争议、已建成且近期有抽水或工程付款的公共谷物田。品种另核供种和两地条件。**田察**需同田五次分隔观察及实付泵班。接管机具还得核原付款方事先掌握、实班和接管后的本地观察。专门订单由相应业务结算核验。交收、试装和对照只对相应持有者累计。研究与学习不能代替下单。**增线**沿用基线工艺要求，另核新知识。连轧、调节器和混纺按 `formal_tech_routes.rs::extension_market_ready` 核销路、报价与投入，研究看一班，安装看全线。连轧还要工业投入需求。

| 技术 ID | 中文 | 来源 | 正式可研究及条件 | 掌握 | 传播 | 采用条件及实际效果 | 依赖或缺口 |
|---|---|---|---|---|---|---|---|
| `carbide_cutting_tools` | 硬质合金刀具 | 增 | 1927/磨料、机床，刀片返修实耗或返修军械实领 | 研、五批合格返修 | 军械实领可作观察 | 合格机械厂供硬质刀片，实付返修换刀工时 8→5 | 限 `cutters.rs::finish_cut` 对应订单 |
| `precision_grinders` | 精密磨床 | 增 | 1935/量块、调心轴承，量规备件交收、军用平车卸载或精加工厂预研 | 研、五次合格备件或铁路实卸 | 买卖备件、外厂轴承装车实运 | 机械厂有订单、料、电和工时才交精磨轴承，另核装车 | `grinding.rs::record_grinding`、`grinding/rail.rs::rail_grinder_site` |
| `copying_machine_tools` | 仿形机床 | 增 | 1948/精磨，机械厂同型轴承两次实装、制样可节费 | 研、五组实装比价 | 收件厂实装反馈 | 制样耗钢，匹配型号复用样板，一单可制两件 | 型号变化重核 `copying.rs::copying_quote` |
| `acceptance_sampling` | 抽样验收 | 增 | 1929/质控，买方备件实收或铁路、兵工、机械厂预研 | 研、交收五单 | 买卖双方及第二供方，已知对手缩短间隔 | 四箱改验首尾两箱，超差整退，合格才付款收件 | `sampling.rs::inspect_spares`，中间箱可能漏检 |
| `interchangeable_parts_standards` | 跨厂零件标准 | 增 | 1942/公制、移动装配、质控，同客两厂同量实收或兵工件记录 | 研、五组配对交收 | 收方与新供方比对，已知对手缩短间隔 | 匹配规格和供方资格后两厂分单供备件，按实交验收 | `sampling/standards.rs::compare_spares` |
| `alloy_steel` | 合金钢 | 增 | 1900/炼铁，钢厂有检修报价或预研，政府有军械样、船坞试配 | 研、检修或试装五次 | 含铜件送厂检修、运港试装 | 检验钢厂实耗钢铜交检修件，船坞另核试配 | `alloy.rs`、`alloy/experience.rs::fitting_mastered`，非通用耐蚀钢 |
| `continuous_rolling` | 连续轧板 | 增 | 1928/炼铁、发电机，增线·钢厂或政府装甲板实需 | 研、班·检验钢线直薪、军方五批实装 | 已连轧厂转岗至检验钢线，军方收板验装 | 检验基础加连轧设备，合格钢 7750，废钢 110，电 600 | `formal_army/motor/plate_quality.rs::plate_mastered`，无轻合金板 |
| `light_alloy_sheet` | 轻合金板材 | 增 | 未登，1940/电解铝、连轧 | 无 | — | 无铝板实产或交付 | 电解铝未通，缺原铝领料、轧机用电工时及板材批次 |
| `regional_power_grid` | 区域电网 | 增 | 1910/交流配电，电厂有实发凭据、可用且未占线路和客户报价 | 研 | — | 付工料建线，按余电、距离损耗和客户需求实送 | `industrial_grid.rs::settle_grid`，中断不送 |
| `interconnected_dispatch` | 联网调度 | 增 | 1932/区域电网，在役线路有缺电冲突和可核负载 | 研 | — | 付费设调度席，优先满足合格在产负载，记录实送与限电 | `dispatch.rs::priority_load`，不覆盖受保护负载 |
| `experimental_reactors` | 反应堆研究 | 增 | 未登，1942/晶体分析、质控 | 无 | — | 无核能实验知识结题 | 缺专门试验任务、研究场所、预算与人员占用，资料限定 1950 年前不给商业供电收益 |
| `individual_electric_drives` | 独立电动机 | 增 | 1910/发电机、机床，增线·机械精磨或前·连轧调节 | 研、班·电驱机械或合格连轧双班 | 转岗、调机，钢厂须来自调节线并符双班条件 | 精磨线另装电机，每人 7 小时，用电 735 | 钢厂仅作调节前置 |
| `automatic_regulators` | 自动调节器 | 增 | 1936/三极管、独立电机，增线·已连轧、前两班实付且事先掌握连轧 | 研、班·连轧配对直薪 | 调节线转岗至合格连轧线 | 连轧改装后废钢 110→60，合格钢 7800，电 660 | `tech_pm/industrial.rs::compatible_predecessor` 限原连轧线 |
| `electronic_computers` | 电子计算机 | 增 | 1946/普查制表、三极管，政府统计局有已录入未完成档案和办事员 | 研 | — | 机房建设、供电、工时付款后加快现有档案核对 | `statistics/equipment.rs::computer_study / pay_machine` |
| `transistors` | 晶体管 | 增 | 未登，1947/晶体分析、三极管 | 无 | — | 无小型放大器试制和装备替换 | 缺实验室与电子厂协作试制、器件验收及接收设备改装 |
| `synthetic_rubber` | 合成橡胶 | 增 | 1928/基础化工、高压催化，哈伯厂有重载轮胎询价或预研 | 研、天然胎缺胶复询或外购合成胎重载比对 | 外厂合成胎实购并重载 | 轮胎工位付料电工时，混炼后胎一对，天然胶 20→6，化工料 2→20 | `trucks/tyres.rs::fit_tyres`，非无胶制胎 |
| `catalytic_refining` | 催化炼油 | 增 | 1936/热裂化、高压催化，裂化厂有班单和厂车记录或预研 | 研、裂化班与本厂车领油五次 | — | 装催化装置和分罐，耗油料、化工料、煤与工时，车用汽油每批 900 公斤 | `refining.rs::settle_refining / collect_petrol`，限罐容 |
| `synthetic_fibres` | 合成纤维 | 增 | 1939/基础化工、高压催化，增线·棉纺订单和投入可用 | 研、班·电驱棉纺直薪 | 已混纺厂转岗至电驱棉纺 | 原棉 4000、化工料 1000，电 2520，按混纺线产棉布 | 未另建纤维商品 |
| `pharmaceutical_mass_production` | 药品批量生产 | 增 | 未登，1943/基础化工、质控 | 无 | — | 无标准药品批量交货 | 缺合格制药配方、包装批号、医院采购验收及按实收领药 |
| `motor_trucks` | 载重汽车 | 增 | 1911/内燃、调心轴承，机械厂有同中心购车方或军运供应场所 | 研、外购厂车五次实卸 | 外厂交车后自营短驳并卸货 | 机械厂交车，买方付司机、油料及车辆费用后按装货量短驳。军用另核双方知识及后勤 | `trucks.rs::settle_factory_trucks / dispatch_factory_trucks` |
| `supercharged_engines` | 增压发动机 | 增 | 1930/压燃、合金钢，政府有远洋艇船坞试件和试装付款 | 研 | — | 付钢、机械和工时装艇，按实航使用，航后检修 | `alloy/engines.rs::engine_shifts / boost_departed`，无通用机车加成 |
| `gas_turbines` | 燃气轮机 | 增 | 未登，1939/汽轮发电、耐蚀铬钢 | 无 | — | 无燃气机组试制 | 耐蚀钢前置未通，缺耐热件、精加工机组订单及台架验收 |
| `disease_resistant_crops` | 抗病品种 | 增 | 1930/杂交育种、种检，政府同田同作物同供种场两次付费对照，播期隔至少 150 日且有病损 | 研 | — | 合格来源再播种，病害发生时登记条带损失 10%→5% | `agriculture_resistance.rs::witness / certified_seed`，种子交付不授知 |
| `regional_variety_trials` | 区域品种试验 | 增 | 1945/推广网络、方差分析，政府收到同中心两处公田的配对种批 | 研 | — | 向春麦或双交玉米实产场购种，付运费和播种工钱，对照收成后择优扩种 | `agriculture_variety.rs::received_seed_pair / prepare_seed_strips`，采购还核田间对照与种检 |
| `crop_rotation` | 轮作制度 | 增 | 1910/田间对照，公田地力低于 0.6 | 研、田察·同田实收 | — | 付工料留覆盖带，28 日内该田少收一成。原付款方下次合格收季磷氮用量 20/25→18/22 一次 | 不与测肥叠加 |
| `irrigation_drainage` | 灌区排涝 | 增 | 1933/坎儿井、土壤调查，公田海拔≤50 米且坡度≤2° | 研、田察·洪涝减产抽水 | — | 付水泥、机械与人工开沟，再清沟。维护起 28 日内挽回该田洪涝损失的三分之一 | 不增灌溉水 |
| `soil_nutrient_analysis` | 土壤养分诊断 | 增 | 1946/土壤调查、方差分析，公田地力≥0.4 | 研、田察·实付基肥 | — | 非休眠期付工买肥。地力≥0.7 时每块磷氮 16/20，其余合格田 18/23，原为 20/25 | 回种当次先用轮作配方 |
| `combine_harvesters` | 联合收割机 | 增 | 1930/农用拖拉机、机械收割，公田麦或黑麦非涝收季，坡度≤3°，20 公顷与年产 20 吨门槛，机手和报价齐 | 研、田察·机耕后麦收 | 接管同田实割记录 | 雇机 8 小时，煤油 34、机械 10。实割至多一吨，该部分手工减三分之一 | 不留机，不增田间产量 |
| `universal_tractor_hitch` | 通用农具挂接 | 增 | 1940/中耕拖拉机，低地公田已有沟和车，非涝生长期有排涝、测肥知识及机手、报价 | 研、田察·同田清沟施肥 | 接管同田挂接实班 | 付钢、机械与 4 小时安装，同车刮沟后换撒肥器 2→1 小时 | `agriculture_tractor.rs::tractor_study_site / operate_tractor`，测肥最早 1946 |
| `food_canning` | 罐头加工 | 增 | 1900/炼铁，增线·罐藏 | 研、班·肉鱼罐藏 | 转岗 | 另需机床、卷封机和杀菌釜。每批加钢 100，普工减至 340，耐储食品仍为 4600 | 包材进残余，不算口粮 |
| `mechanical_grain_drying` | 谷物机械烘干 | 增 | 1935/谷物分级、发电机，公田涝收、有留粮需求和报价 | 研、田察·涝收实留 | 接管同田存续干粮比对 | 备粮期付煤 12、机械 4、工时 4。实留湿粮最多一吨，失水 2%，该批随后 112 日通常腐损减半 | `formal_macro/local/seasonal.rs::dry_retained / pantry_loss`，燃煤驱动 |
| `cold_storage_transshipment` | 冷藏中转 | 增 | 1930/离心制冷、冷藏船运，商户有本地鲜货库存、海运、付费码头冷班与可用冷舱 | 研 | — | 每班限一票，核舱容和首程候船时间，扣除有效冷藏分钟 | `quay_cooling.rs::reserve_quay / quay_minutes`，不减航行时间 |
| `quick_freezing` | 速冻食品 | 增 | 1940/离心制冷，肉品厂近期有报价与实班或预研 | 研 | — | 付冷间、冷车、零售冷柜、电料和工钱，按一吨肉品结算冷运 | `freezing.rs::settle_frozen_shipments`，限该票肉品 |
| `heavy_haul_rail` | 重载货运 | 增 | 1926/蒸汽铁路、空气制动、合金钢，政府 90 日内有已付铁矿到货，原线仍开放 | 研 | — | 付轨料、钢、枕木和安装工时，次日起合格线路增运铁矿，抵达才记实绩 | `rail_loads.rs::upgraded_ore_route / land_ore`，不增其他货种 |
| `diesel_electric_locomotives` | 柴电机车 | 增 | 1935/蒸汽铁路、压燃、发电机，美国商户有蒸汽机车、未暂停的实运线路和炼厂报价 | 研 | — | 购机车和检修设施，另签炼厂合同。每吨单独进料最多验收 80 公斤，改算补给时间 | `trains/fuel.rs::saving`，不改线速 |
| `centralized_traffic_control` | 集中行车控制 | 增 | 1945/闭塞联锁、民用电报，政府 90 日内有实到对向会车且两线开放 | 研 | — | 付料与工时装信号所，次日起把会车等待前移至进站前 | `signals.rs::coordinate_new_train`，标准时对照另计 |
| `reinforced_concrete_bridges` | 钢筋混凝土桥 | 增 | 1910/炼铁，政府有桥址首单、路权、实付工班及木材机械钢和水泥报价 | 研 | — | 支付施工，养护 28 日并试载，接入公路后按验收等级限 10 或 30 吨 | `roads/bridges.rs::settle_bridges / bridge_for_road`，不提高车辆载量 |
| `paved_trunk_roads` | 干线铺装 | 增 | 1932/跨区干线，政府有验收开放的二级路 | 研、同线干湿月与异区养护五班 | — | 付工料升三级，通行速度由湿季 9、干季 12 升至全年 15 公里/时，容量 24→32 | `transport/operations/roads.rs::Road::profile`，仍核限行 |
| `prefabricated_housing` | 装配式住宅 | 增 | 1947/移动装配、连轧，政府有已付住房报告，缺房≥2，路通、供水≥28、有本地供电班 | 研、异区旧房维修与传统房交付仍短缺五单 | — | 买预制件、施工并接通水电，验收后才计可用住房 | `prefab.rs::panel_study / buy_panel_sets / connect_panels`，空壳不计 |
| `welded_hulls` | 焊接船体 | 增 | 1928/合金钢、发电机，政府已有驱逐舰交付和母港船坞报价 | 研、同组试焊与断口检验五轮 | — | 付焊工与用料，验收 900 公斤驱逐舰船段，投入对应造舰订单 | `formal_navy/welding.rs::welding_site / settle_welding`，试片不作船段 |
| `sectional_shipbuilding` | 分段造船 | 增 | 1942/焊接船体、跨厂零件标准，政府两港异厂有已验船段，运输舰可载运 | 研、两厂同型船段验收对照五轮 | 同一政府两厂比对，无跨国授知 | 实船运送，卸货、合拢验收后按并行工时抵造舰工期 | `welding/sections.rs::section_site / receive_sections / panel_days`，运输另核燃料和通航 |
| `metal_airframes` | 金属机体 | 增 | 未登，1925/动力飞行、电解铝 | 无 | — | 无金属机体交付或耐久变化 | 电解铝未通，缺铝材供应、专用工装和机体制造验收 |
| `long_range_airliners` | 远程客机 | 增 | 未登，1935/金属机体、内燃 | 无 | — | 无远程客机减停航段 | 金属机体未通，缺适配机场及航程、载客、油量联算。水上客运不能代替 |
| `turbojets` | 涡轮喷气发动机 | 增 | 未登，1941/燃气轮机、精磨 | 无 | — | 无喷气动力交付与出勤变化 | 燃气轮机未通，缺喷气试制、批量供应和检修状态对出勤的约束 |

## 专项结算入口

- [第六组观察与传播](learning.md)列实付班次、票据和许可边界。铁路区域资格由 `formal_technology_v2/rail.rs` 按两端实运核定。持有组织的蒸汽铁路另查 `formal_freight/trains/learning.rs::train_mastered` 和 `formal_technology_v2/work_orders.rs::Orders::learned`。课班只授办学主题，见 `formal_technology_exchange/classes.rs::SUBJECTS`。
- 钢材与机件查 `formal_ai/asset_depreciation/` 下的 `alloy.rs::alloy_adoption`、`alloy/cutters/contact.rs::cutter_mastered`、`sampling.rs::spare_adoption`、`sampling/grinding.rs::grinder_adoption`。车辆、轮胎和领油分别查 `formal_organization_activity/trucks/` 下的 `learning.rs::lorry_mastered`、`tyres/learning.rs::rubber_learned`、`refinery.rs::refinery_mastered`。军车见 `formal_army/motor.rs::motor_adoption`。
- 公田选题和付款查 `formal_ai/agriculture_trials.rs::field_research_subjects / operate_field_trials`。实收、对照和接管查同目录 `agriculture_observations.rs::observe_field_work`、`agriculture_learning.rs::field_contact / machine_sample`、`agriculture_variety.rs::dispatch_seed_lots / observe_seed_strips`。工时、损耗和收成由 `formal_macro/resources.rs` 和 `formal_macro/ag_modernization.rs::effect` 结算。
- 铁路、信号和公路查 `formal_finance/` 下的 `rail_loads.rs::rail_study_site / settle_rail_loads`、`signals.rs::control_site / settle_signals`、`roads/learning.rs::observe_road`、`roads/checkout.rs::pay_road_shift`。机车合同见 `formal_freight/trains/fuel/orders.rs::diesel_study_site`。船段见 `formal_navy/welding/experience.rs::yard_mastered`。住宅见 `formal_technology_v2/prefab.rs`。
- [原料供给与余项](../TECHNOLOGY_HANDOFF.md#L697)列缺货品号及交接分工。`tech_v2/prototyping.rs::propose / advance` 对电解铝和耐蚀钢返回 `SealedFeedstock`。`tech_v2/mod.rs::record_furnace_work` 只记高炉工作量。`tech_v2/catalog_audit.rs::formal_pm_requirements` 只桥接电驱棉纺、电驱造纸和平炉。`formal_tech.rs::technology_modifier_basis_points` 现值为零。不能用目录修正值补算其他产量。
